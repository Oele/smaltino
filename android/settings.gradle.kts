// The Android side of smaltino: one module, the app. The Rust core and its Kotlin bindings are
// not in git: scripts/build-android.sh makes them before it runs Gradle.

pluginManagement {
    repositories {
        google()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    // Every dependency comes from the repositories named here, never from one that a
    // module adds on its own.
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        google()
        mavenCentral()
        // One library that LiveKit's Android SDK is built on (audioswitch, which picks the
        // earpiece, the speaker or a headset for a call) is published here and nowhere
        // else. Nothing but that comes from here.
        maven {
            url = uri("https://jitpack.io")
            content { includeGroup("com.github.davidliu") }
        }
        // The Kotlin half of the Rust crate rustls-platform-verifier, through which the
        // core has Android check certificates. Its makers publish it here and nowhere else.
        maven {
            url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/")
            content { includeGroup("org.rustls") }
        }
    }
}

rootProject.name = "smaltino"
include(":app")
