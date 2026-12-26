import com.android.build.api.AndroidPluginVersion
import com.android.build.api.artifact.ScopedArtifact
import com.android.build.api.artifact.SingleArtifact
import com.android.build.api.instrumentation.AsmClassVisitorFactory
import com.android.build.api.instrumentation.ClassContext
import com.android.build.api.instrumentation.ClassData
import com.android.build.api.instrumentation.FramesComputationMode
import com.android.build.api.instrumentation.InstrumentationParameters
import com.android.build.api.instrumentation.InstrumentationScope
import com.android.build.api.variant.ScopedArtifacts
import java.io.ByteArrayOutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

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

// The network security configuration of a released build: rustls-platform-verifier's (its
// library brings one, which says what Android's own network code may reach without TLS:
// nothing, but the revocation lists of certificate authorities), with the device itself added.
// A call's SFU is reached by LiveKit's library, through Android's network code, and the core
// takes one on the device over plain WebSocket as it takes such a homeserver (transport.rs:
// `localhost`, `127.0.0.1`, `::1`); without this Android refused it ("CLEARTEXT
// communication to localhost not permitted by network security policy"). Made from the
// library's at each build, so that its list stays that of the version in Cargo.lock. Debug
// builds have one of their own (src/debug).
abstract class NetworkOnThisDevice : DefaultTask() {
    /** The library's archive, with its configuration among its resources. */
    @get:InputFiles
    abstract val verifier: ConfigurableFileCollection

    /** Resources of the build: its configuration under the library's name, in its place. */
    @get:OutputDirectory
    abstract val res: DirectoryProperty

    @get:Inject
    abstract val archives: ArchiveOperations

    @TaskAction
    fun write() {
        val theirs = archives.zipTree(verifier.singleFile)
            .matching { include("res/xml/network_security_config.xml") }
            .singleFile.readText()
        val end = theirs.lastIndexOf("</network-security-config>")
        check(end >= 0 && "<base-config cleartextTrafficPermitted=\"false\"" in theirs) {
            "rustls-platform-verifier's network security configuration is not what it was: look at it again"
        }
        val onThisDevice = """
            |  <!-- Added by Smaltino's build (app/build.gradle.kts): an SFU on the device itself. -->
            |  <domain-config cleartextTrafficPermitted="true">
            |    <domain includeSubdomains="false">localhost</domain>
            |    <domain includeSubdomains="false">127.0.0.1</domain>
            |    <domain includeSubdomains="false">::1</domain>
            |  </domain-config>
            |
        """.trimMargin()
        val ours = res.file("xml/network_security_config.xml").get().asFile
        ours.parentFile.mkdirs()
        ours.writeText(theirs.substring(0, end) + onThisDevice + theirs.substring(end))
    }
}

val verifierArchive by configurations.creating {
    isCanBeConsumed = false
    isTransitive = false
}

// Whether the tests run against the build that R8 made small (the build type `minified`)
// instead of the quick debug build: scripts/build-android.sh and scripts/test-android.sh with
// --minified say so.
val testsMinified = providers.gradleProperty("smaltino.tested").orNull == "minified"

// R8 itself, as this version of the Android Gradle plugin has it: for the tool that comes with
// it and says what one set of classes uses of another (KeptForTests).
val r8 by configurations.creating {
    isCanBeConsumed = false
    isTransitive = false
}

// What native code finds by name has to be in a minified build under that name, and R8 cannot
// see that it is used: the core's bindings go through JNA, which is one big lookup by name, and
// WebRTC and the certificate check look up classes from C++ and Rust. minify.pro keeps them.
// This looks whether it did, in the APK or bundle as it comes out, and stops the build where
// something is gone: scripts/check-minified.py, which says what it goes by.
abstract class NativeNamesAreThere : DefaultTask() {
    /** Every class of the app before R8, its own and the libraries'. */
    @get:Classpath
    abstract val jars: ListProperty<RegularFile>

    @get:Classpath
    abstract val folders: ListProperty<Directory>

    /** The folder with the APK, or the bundle's file. */
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val packed: ConfigurableFileCollection

    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val script: RegularFileProperty

    /** What it said when all was there. */
    @get:OutputFile
    abstract val said: RegularFileProperty

    @get:Inject
    abstract val processes: ExecOperations

    @TaskAction
    fun look() {
        val packages = packed.asFileTree.files.filter { it.extension == "apk" || it.extension == "aab" }
        check(packages.isNotEmpty()) { "no APK or bundle to look into" }
        val classes = temporaryDir.resolve("classes.txt")
        classes.writeText((jars.get() + folders.get()).joinToString("") { "${it.asFile.path}\n" })
        val words = ByteArrayOutputStream()
        val ended = processes.exec {
            commandLine(listOf("python3", script.get().asFile.path, "--classes", classes.path) + packages.map { it.path })
            standardOutput = words
            errorOutput = words
            isIgnoreExitValue = true
        }
        if (ended.exitValue != 0) throw GradleException(words.toString().trim())
        said.get().asFile.writeText(words.toString())
    }
}

// What the tests use of the app and of the libraries in it, as rules that keep it: for the
// build type `minified` alone, which the tests run against. The tests are an APK of their own,
// that finds the app's classes in the app; R8 does not know them, and would leave out, or make
// one with something else, what only they use (their stand-ins' places, a function of Kotlin's
// library that no line of the app calls). R8's own tool reads the list out of the tests as they
// were compiled, so that it is exactly what they use, and no more.
//
// So a test cannot show that something only it uses is gone from the published build, which has
// none of these rules; nor need it. For what is found by name the published build is looked
// into by itself (NativeNamesAreThere).
abstract class KeptForTests : DefaultTask() {
    @get:Classpath
    abstract val appJars: ListProperty<RegularFile>

    @get:Classpath
    abstract val appFolders: ListProperty<Directory>

    @get:Classpath
    abstract val testJars: ListProperty<RegularFile>

    @get:Classpath
    abstract val testFolders: ListProperty<Directory>

    /** Android's own classes: not the app's to keep. */
    @get:Classpath
    abstract val platform: ListProperty<RegularFile>

    @get:Classpath
    abstract val tool: ConfigurableFileCollection

    @get:OutputFile
    abstract val rules: RegularFileProperty

    @get:Inject
    abstract val processes: ExecOperations

    @TaskAction
    fun trace() {
        // (The tool reads archives and single classes, not folders: a folder is made an archive.)
        fun all(kind: String, jars: List<RegularFile>, folders: List<Directory>): List<String> =
            jars.map { it.asFile.path } + folders.mapIndexed { index, folder ->
                val archive = temporaryDir.resolve("$kind-$index.jar")
                ZipOutputStream(archive.outputStream().buffered()).use { out ->
                    out.setLevel(0)
                    folder.asFileTree.matching { include("**/*.class") }.visit {
                        if (!isDirectory) {
                            out.putNextEntry(ZipEntry(path))
                            file.inputStream().use { it.copyTo(out) }
                            out.closeEntry()
                        }
                    }
                }
                archive.path
            }
        val traced = temporaryDir.resolve("traced.pro")
        val arguments = listOf("--keep-rules", "--map-diagnostics", "error", "info", "--output", traced.path) +
            platform.get().flatMap { listOf("--lib", it.asFile.path) } +
            all("app", appJars.get(), appFolders.get()).flatMap { listOf("--target", it) } +
            all("tests", testJars.get(), testFolders.get()).flatMap { listOf("--source", it) }
        val words = ByteArrayOutputStream()
        val ended = processes.javaexec {
            classpath = tool
            mainClass = "com.android.tools.r8.tracereferences.TraceReferences"
            maxHeapSize = "1g"
            args(arguments)
            standardOutput = words
            errorOutput = words
            isIgnoreExitValue = true
        }
        if (ended.exitValue != 0) throw GradleException("what the tests use of the app could not be read:\n$words")
        val kept = traced.readText()
        check("-keep class net.oele.smaltino." in kept) { "the tests use nothing of the app? What the tool wrote is not read right" }
        // (Each may be made public, as R8 does with whatever no rule keeps: it gives what extends
        // one of Kotlin's own, that only their package may see, another package.)
        val rule = Regex("^-keep ", RegexOption.MULTILINE)
        rules.get().asFile.writeText(
            "# What the tests use of the app (KeptForTests in build.gradle.kts): for the build type `minified` alone.\n" +
                kept.replace(rule, "-keep,allowaccessmodification ") +
                "# And what a test finds by its name (UnbrokenTest).\n" +
                "-keep class io.livekit.android.util.CoroutineUtilKt { *** debounce(...); }\n",
        )
    }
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
        // Which version this is: said by scripts/build-android.sh for a build that is meant
        // for a phone. A build for the emulator and the tests is version 1 of nothing.
        val number = providers.gradleProperty("smaltino.versionCode").orNull?.toInt()
        val revision = providers.gradleProperty("smaltino.versionName").orNull
        versionCode = number ?: 1
        // Android's app info and the Version row in About both use this label.
        versionName = if (number != null && !revision.isNullOrBlank()) "$number ($revision)" else revision ?: "dev"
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
    // Which build the tests are made for and run against.
    testBuildType = if (testsMinified) "minified" else "debug"
    buildTypes {
        release {
            // Made small by R8: code and resources that nothing uses stay out. What is found by
            // name is kept by minify.pro and by the rules that libraries bring, and
            // NativeNamesAreThere looks whether it was.
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "minify.pro")
            if (keystore != null) {
                signingConfig = signingConfigs.getByName("own")
            } else if (providers.gradleProperty("smaltino.debugSigned").orNull == "1") {
                // A release build to try out, signed with the debug key every developer has:
                // never one to publish (the publish scripts check who signed what they send).
                signingConfig = signingConfigs.getByName("debug")
            }
        }
        // The release build as the tests run against it (scripts/test-android.sh --minified):
        // made small in the same way, and no build to debug, but signed with the debug key and
        // with what the tests need added: what they use of the app (KeptForTests).
        create("minified") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += "release"
            testProguardFiles("minify-tests.pro")
        }
        // Whether tests run against this build, for what a published build is not to have: a
        // test let in (Kept.readForTests), and servers on plain HTTP (Platform). Not DEBUG,
        // which the build type `minified` is not.
        configureEach { buildConfigField("boolean", "TESTED", "${name != "release"}") }
    }

    // Two builds of the same app, with the same name and key, each able to update the other.
    // What differs is said by the object `Built` in each one's folder (src/website, src/play;
    // Distribution.kt), and by what each one's manifest adds to the shared one or takes from it.
    flavorDimensions += "distribution"
    productFlavors {
        // The APK on the project's own site (scripts/publish-android.sh): it fetches and offers
        // its newer versions itself (Updater.kt), can stay connected where there is no push
        // (StayConnected.kt), and shows the device's recent photos in the attach panel.
        create("website") {
            dimension = "distribution"
            isDefault = true
            // Where newer versions are to be found (Updater.kt), as scripts/publish-android.sh
            // says: the releases of the project's repository on GitHub
            // (https://github.com/OWNER/NAME/releases), and the folder on the project's own site
            // to ask where GitHub has no answer. Without the one, or the other, the app does
            // without it; a build for the emulator and the tests has neither and looks nowhere.
            buildConfigField("String", "RELEASES", "\"${providers.gradleProperty("smaltino.releases").orNull.orEmpty()}\"")
            buildConfigField("String", "UPDATES", "\"${providers.gradleProperty("smaltino.updates").orNull.orEmpty()}\"")
        }
        // The app in Google Play (scripts/publish-play.sh), as Play's rules have it: Play
        // updates it, its devices have Google's push, photos are picked through Android's
        // own picker without the permission to read them all, and one's place is sent once
        // through Android's location button.
        create("play") {
            dimension = "distribution"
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
            // What the app holds that others made, with their licences (scripts/licences.py).
            assets.directories += "generated/assets"
            // What comes with both apps, kept once, with the web client: the stickers.
            assets.directories += "../../web/public/bundled"
            // And the words of the other languages: nl.json, es.json.
            assets.directories += "../../web/src/i18n"
        }
        getByName("androidTest") {
            // The sample files that every app strips of their metadata (MediaMetadataTest).
            assets.directories += "../../tests/fixtures/metadata"
            assets.directories += "../../tests/fixtures/video"
        }
    }
}

// LiveKit's `debounce` lets a new request break off the one before it, also where that was past
// its wait and at work. The request it is there for makes an offer to the SFU: broken off after
// the offer was set and before it was sent, the connection waits for an answer that cannot come,
// and nothing we say or show in that call is ever heard or seen (six of 184 joins in the lab
// until 2026-12-25). LiveKit mended it on 2026-12-15 (client-sdk-android #1097), after 2.32.0.
// Until there is a release with that, the one call in `debounce` that does the work goes through
// `unbroken` (Unbroken.kt), which is what LiveKit's own repair does. To be taken out with it:
// UnbrokenTest then has to pass without.
abstract class UnbrokenOffers : AsmClassVisitorFactory<InstrumentationParameters.None> {
    override fun isInstrumentable(classData: ClassData) =
        classData.className == "io.livekit.android.util.CoroutineUtilKt\$debounce\$1\$1"

    override fun createClassVisitor(classContext: ClassContext, nextClassVisitor: ClassVisitor): ClassVisitor {
        val api = instrumentationContext.apiVersion.get()
        return object : ClassVisitor(api, nextClassVisitor) {
            var changed = 0

            override fun visitMethod(access: Int, name: String, descriptor: String, signature: String?, exceptions: Array<out String>?): MethodVisitor? {
                val next = super.visitMethod(access, name, descriptor, signature, exceptions)
                if (name != "invokeSuspend") return next
                return object : MethodVisitor(api, next) {
                    override fun visitMethodInsn(opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean) {
                        if (owner == "kotlin/jvm/functions/Function2" && name == "invoke") {
                            changed++
                            super.visitMethodInsn(
                                Opcodes.INVOKESTATIC, "net/oele/smaltino/UnbrokenKt", "unbroken",
                                "(Lkotlin/jvm/functions/Function2;Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;", false,
                            )
                        } else {
                            super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
                        }
                    }
                }
            }

            override fun visitEnd() {
                check(changed == 1) { "LiveKit's debounce is not what it was ($changed places): look at UnbrokenOffers again" }
                super.visitEnd()
            }
        }
    }
}

androidComponents {
    onVariants { variant ->
        variant.instrumentation.transformClassesWith(UnbrokenOffers::class.java, InstrumentationScope.ALL) {}
        variant.instrumentation.setAsmFramesComputationMode(FramesComputationMode.COPY_FRAMES)
    }
    onVariants(selector().all()) { variant ->
        if (variant.buildType == "debug") return@onVariants
        val title = variant.name.replaceFirstChar(Char::uppercase)
        // A released build's network security configuration, in the place of the library's.
        val network = tasks.register<NetworkOnThisDevice>("${variant.name}NetworkOnThisDevice") {
            verifier.from(verifierArchive)
        }
        variant.sources.res?.addGeneratedSourceDirectory(network, NetworkOnThisDevice::res)

        // Whether what native code finds by name is still there: in the APK, and in the bundle.
        for ((kind, done, artifact) in listOf(
            Triple("Apk", "assemble$title", variant.artifacts.get(SingleArtifact.APK)),
            Triple("Bundle", "bundle$title", variant.artifacts.get(SingleArtifact.BUNDLE)),
        )) {
            val names = tasks.register<NativeNamesAreThere>("check${title}${kind}Names") {
                packed.from(artifact)
                script = rootProject.layout.projectDirectory.file("../scripts/check-minified.py")
                said = layout.buildDirectory.file("outputs/names/${variant.name}/$kind.txt")
            }
            variant.artifacts.forScope(ScopedArtifacts.Scope.ALL).use(names)
                .toGet(ScopedArtifact.CLASSES, NativeNamesAreThere::jars, NativeNamesAreThere::folders)
            tasks.configureEach { if (name == done) dependsOn(names) }
        }

        // What the tests use of the app, kept in the build that they run against.
        val tests = variant.androidTest ?: return@onVariants
        val used = tasks.register<KeptForTests>("keep${title}ForTests") {
            platform = sdkComponents.bootClasspath
            tool.from(r8)
            rules = layout.buildDirectory.file("intermediates/kept-for-tests/${variant.name}.pro")
        }
        variant.artifacts.forScope(ScopedArtifacts.Scope.ALL).use(used)
            .toGet(ScopedArtifact.CLASSES, KeptForTests::appJars, KeptForTests::appFolders)
        tests.artifacts.forScope(ScopedArtifacts.Scope.ALL).use(used)
            .toGet(ScopedArtifact.CLASSES, KeptForTests::testJars, KeptForTests::testFolders)
        variant.proguardFiles.add(used.flatMap { it.rules })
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
    // Its archive itself, for the configuration that a released build adds to (NetworkOnThisDevice).
    verifierArchive("org.rustls:rustls-platform-verifier:${verifierVersion.get()}@aar")

    // R8, as part of the Android Gradle plugin of the version that the root build file names.
    r8("com.android.tools.build:builder:${AndroidPluginVersion.getCurrent().version}")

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
    implementation("io.livekit:livekit-android:2.32.0")
    // Videos made smaller before they are sent (Attachments.kt): Android's own encoders, driven.
    implementation("androidx.media3:media3-transformer:1.11.1")
    implementation("androidx.media3:media3-effect:1.11.1")
    implementation("androidx.media3:media3-common:1.11.1")
    // Guava, which Media3 brings (1.11.1 asks for 33.3.1-android, and its kotlinx-coroutines-guava
    // for 32.0.0-jre), at a version past the advisory GHSA-xxph-c9ww-hj94 (Java deserialization of
    // its compact collections). The app deserializes nothing that way, but scanners go by the
    // version. The -android one, as Android's build of it: never -jre. Remove once Media3 asks
    // for this or newer itself.
    constraints {
        implementation("com.google.guava:guava:33.7.2-android")
    }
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
    // SVG drawings drawn as pictures (Svg.kt): AndroidSVG, Apache-2.0, with nothing of its own
    // to bring. It fetches nothing and runs no scripts (what a drawing names elsewhere is asked
    // of a resolver, and the app registers none).
    implementation("com.caverock:androidsvg-aar:1.4")
    // Google Play's build only: Android's photo picker inside the attach panel (Android 14 with
    // the SDK extension 15 on). The Views library, in an AndroidView: its Compose half needs a
    // compileSdk of 37.1, which the SDK here does not have.
    "playImplementation"("androidx.photopicker:photopicker-embedded:1.0.0-beta01")
    // And Android's location button, for sending one's place once (Android 17 draws it; before
    // that it is the library's own button, which asks as the app always did).
    "playImplementation"("androidx.core.locationbutton:locationbutton:1.0.0-alpha01")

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
    // Stands in for Android's embedded photo picker in Google Play's build.
    "androidTestPlayImplementation"("androidx.photopicker:photopicker-embedded-testing:1.0.0-beta01")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    "minifiedImplementation"("androidx.compose.ui:ui-test-manifest")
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
