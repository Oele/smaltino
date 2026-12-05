plugins {
    // The Android Gradle plugin compiles Kotlin itself since version 9. It decides which
    // Gradle, build-tools and NDK fit: see gradle.properties and
    // gradle/wrapper/gradle-wrapper.properties.
    id("com.android.application") version "9.5.1" apply false
    // The Compose compiler, which must be of the Kotlin version that the Android Gradle
    // plugin brings along (2.2.10 with 9.5.1).
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10" apply false
}
