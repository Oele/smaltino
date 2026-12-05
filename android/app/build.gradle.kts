plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val home = providers.gradleProperty("smaltino.home").orNull ?: "https://smaltino.invalid/"
val abis = providers.gradleProperty("smaltino.abis").get().split(",")

// The version of the crate rustls-platform-verifier-android in Cargo.lock. Its Kotlin half,
// among the dependencies below, must be the same one.
val verifierVersion = providers
    .fileContents(rootProject.layout.projectDirectory.file("../Cargo.lock"))
    .asText
    .map { lock ->
        val lines = lock.lines()
        val at = lines.indexOf("name = \"rustls-platform-verifier-android\"")
        check(at >= 0) { "rustls-platform-verifier-android is not in Cargo.lock" }
        lines[at + 1].substringAfter('"').substringBefore('"')
    }

android {
    namespace = "net.oele.smaltino"
    // Android 17, the newest platform that Android Gradle plugin 9.5 knows.
    compileSdk = 37
    ndkVersion = providers.gradleProperty("smaltino.ndkVersion").get()

    defaultConfig {
        applicationId = "net.oele.smaltino"
        minSdk = providers.gradleProperty("smaltino.minSdk").get().toInt()
        targetSdk = 37
        // Which version this is, and where newer ones are to be found: said by
        // scripts/build-android.sh for a build that is meant for a phone (Updater.kt). A
        // build for the emulator and the tests is version 1 of nothing, and looks nowhere.
        versionCode = providers.gradleProperty("smaltino.versionCode").orNull?.toInt() ?: 1
        versionName = providers.gradleProperty("smaltino.versionName").orNull ?: "dev"
        buildConfigField("String", "UPDATES", "\"${providers.gradleProperty("smaltino.updates").orNull.orEmpty()}\"")
        // A key for Giphy, where the build was given one; without it there is no GIF search.
        buildConfigField("String", "GIPHY", "\"${providers.gradleProperty("smaltino.giphy").orNull.orEmpty()}\"")
        // Being woken through Firebase (Push.kt): the project the app belongs to, read
        // from the google-services.json that the build was pointed at, and the push
        // gateway that the homeserver is to call. Without them the app has no push.
        val firebase = providers.gradleProperty("smaltino.firebase").orNull?.let { path ->
            val said = groovy.json.JsonSlurper().parse(file(path)) as Map<*, *>
            val project = said["project_info"] as Map<*, *>
            val client = (said["client"] as List<*>).map { it as Map<*, *> }.firstOrNull { one ->
                ((one["client_info"] as Map<*, *>)["android_client_info"] as Map<*, *>)["package_name"] == "net.oele.smaltino"
            } ?: throw GradleException("$path has no Android app net.oele.smaltino: add it to the Firebase project, and fetch the file again")
            mapOf(
                "FIREBASE_APP_ID" to (client["client_info"] as Map<*, *>)["mobilesdk_app_id"],
                "FIREBASE_API_KEY" to ((client["api_key"] as List<*>).first() as Map<*, *>)["current_key"],
                "FIREBASE_PROJECT" to project["project_id"],
                "FIREBASE_SENDER" to project["project_number"],
            )
        }
        for (name in listOf("FIREBASE_APP_ID", "FIREBASE_API_KEY", "FIREBASE_PROJECT", "FIREBASE_SENDER")) {
            buildConfigField("String", name, "\"${firebase?.get(name) ?: ""}\"")
        }
        buildConfigField("String", "PUSH_GATEWAY", "\"${providers.gradleProperty("smaltino.push").orNull.orEmpty()}\"")
        // A private redirect scheme for this build's home (chat.example.org: org.example.chat).
        // Debug and self-hosted builds use it, as does a device where the release App Link
        // does not resolve to Smaltino.
        val comesBack = home.substringAfter("://").substringBefore("/").substringBefore(":").split(".").reversed().joinToString(".")
        buildConfigField("String", "HOME", "\"$home\"")
        buildConfigField("String", "OAUTH_SCHEME", "\"$comesBack\"")
        manifestPlaceholders["oauthScheme"] = comesBack
        // The usual runner, which can also start the app in another language (Runner.kt).
        testInstrumentationRunner = "net.oele.smaltino.Runner"
        // JNA brings its own library for every processor there is. Without this the app
        // would install on a phone that the core was not built for, and stop at the first call.
        ndk {
            abiFilters += abis
        }
    }

    // The key that published builds are signed with (scripts/publish-android.sh says where
    // it is). Android takes a newer version only from the same key, so it lives outside the
    // repository and its password is read from a file beside it, not from the command line.
    val keystore = providers.gradleProperty("smaltino.keystore").orNull
    if (keystore != null) {
        signingConfigs {
            create("own") {
                storeFile = file(keystore)
                storePassword = file("$keystore".removeSuffix(".jks") + ".password").readText().trim()
                // The key's name in the store, from before the app was called smaltino: the
                // same key signs on, so the name stays (as does its subject, CN=smalt).
                keyAlias = "smalt"
                keyPassword = storePassword
            }
        }
    }
    buildTypes {
        release {
            // As it is built, without shrinking: the bindings are called by name from the core.
            isMinifyEnabled = false
            if (keystore != null) signingConfig = signingConfigs.getByName("own")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    // Where scripts/build-android.sh leaves the core: the bindings as Kotlin source, and
    // one libsmaltino_ffi.so for each processor.
    sourceSets {
        // Only the distributed app claims the project's domain. Other release homes and
        // development builds retain the private scheme derived from their own home.
        if (home == "https://chat.cluephone.org/") {
            getByName("release").manifest.srcFile("src/official/AndroidManifest.xml")
        }
        getByName("main") {
            kotlin.directories += "generated/kotlin"
            jniLibs.directories += "generated/jniLibs"
            // What comes with both apps, kept once, with the web client: the stickers.
            assets.directories += "../../web/public/bundled"
            // And the words of the other languages: nl.json, es.json.
            assets.directories += "../../web/src/i18n"
        }
    }
}

dependencies {
    // What the generated bindings need: JNA to call into the library (as an Android
    // archive, which carries JNA's own native half), and coroutines for the `suspend`
    // functions that `async` calls become.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // Being woken by the homeserver through Google (Push.kt).
    implementation("com.google.firebase:firebase-messaging:26.0.2")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // Certificates checked by Android: the Kotlin half of a crate inside the core.
    implementation("org.rustls:rustls-platform-verifier:${verifierVersion.get()}")

    // The interface: Compose with Material 3. The bill of materials names the versions.
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.ui:ui")
    // (Which Compose's Text draws emoji with; the picker asks it what it draws. The version
    // Compose brings.)
    implementation("androidx.emoji2:emoji2:1.4.0")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.0")

    // Calls: the media, which is LiveKit's (the Matrix side is vermiculatum's, in the core).
    implementation("io.livekit:livekit-android:2.30.0")
    // Videos made smaller before they are sent (Attachments.kt): Android's own encoders, driven.
    implementation("androidx.media3:media3-transformer:1.11.1")
    implementation("androidx.media3:media3-effect:1.11.1")
    implementation("androidx.media3:media3-common:1.11.1")
    // Push without Google, through a distributor the user installed (UnifiedPushing.kt).
    // (Its crypto library as made for Android: the plain one brings the whole of protobuf,
    // which clashes with the light one Firebase brings.)
    implementation("org.unifiedpush.android:connector:3.3.5") {
        exclude(group = "com.google.crypto.tink", module = "tink")
    }
    implementation("com.google.crypto.tink:tink-android:1.23.0")
    // The app lock's fingerprint (AppLock.kt).
    implementation("androidx.biometric:biometric:1.1.0")
    // Its activity (MainActivity) of a Fragment library that knows the Activity Result API:
    // the one biometric brings (1.2) refuses the request codes of every picker, camera and
    // permission asked for through it ("Can only use lower 16 bits for requestCode").
    implementation("androidx.fragment:fragment-ktx:1.8.9")
    // Map tiles kept as their caching headers say (Map.kt); LiveKit brings this version already.
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    // Signing in with a QR code: the code drawn (ZXing) and scanned with the camera
    // (zxing-android-embedded, which needs no Google services). Both Apache-2.0.
    implementation("com.google.zxing:core:3.5.4")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0") { isTransitive = false }

    // Tests that run the app on a device or emulator against a lab homeserver.
    androidTestImplementation(platform("androidx.compose:compose-bom:2026.09.00"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    // Google's accessibility checks, run over every screen the tests pass through.
    androidTestImplementation("androidx.compose.ui:ui-test-junit4-accessibility")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    // Stands in for the system's file picker, which a test cannot work.
    androidTestImplementation("androidx.test.espresso:espresso-intents:3.5.0")
    // Answers what Android itself asks on the screen, outside the app: whether it may capture
    // the screen (CallsTest).
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.3.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}

// The core is built outside Gradle. Without it the app would still assemble, and fail on the
// device instead, so say here what is missing.
val checkCore = tasks.register("checkCore") {
    val generated = layout.projectDirectory.dir("generated")
    val needed = abis.map { "jniLibs/$it/libsmaltino_ffi.so" } +
        listOf("kotlin/net/oele/smaltino/smaltino_ffi.kt", "kotlin/net/oele/smaltino/core/smaltino_core.kt")
    doLast {
        val missing = needed.filterNot { generated.file(it).asFile.isFile }
        if (missing.isNotEmpty()) {
            throw GradleException(
                "The Rust core is not here (${missing.joinToString()}). " +
                    "Run scripts/build-android.sh, which builds it and then runs Gradle.",
            )
        }
    }
}
tasks.named("preBuild") { dependsOn(checkCore) }
