# What R8 has to leave as it is in a released build (build.gradle.kts), and why. The rules that
# libraries bring for themselves come with them (LiveKit, Compose, Firebase, OkHttp and most
# others do) and are not repeated here; nor are those of the Android Gradle plugin's
# proguard-android-optimize.txt (native methods, enums, Parcelables, annotations).
#
# A rule belongs here only for what is found by name, where R8 cannot see it. What native code
# finds by name is looked after by scripts/check-minified.py, in every minified build: it says
# which rule is missing. The rest shows in the tests against such a build
# (scripts/test-android.sh --minified).

# A stack trace says the file and the line. What R8 moved or renamed comes back with the
# mapping file of that version (docs/ANDROID-RELEASES.md).
-keepattributes SourceFile,LineNumberTable

# The core's bindings (UniFFI) call into the library through JNA. JNA's own native half finds
# these classes, their fields and methods by name. (LiveKit's rules say the same today, for the
# bindings of its own library; the core's do not depend on that.)
-keep class com.sun.jna.* { *; }
# Parts of JNA for desktops, which Android has not.
-dontwarn java.awt.**

# What the bindings hand to the core and get back lies in memory as these classes' fields have
# it: JNA reads which fields there are, and makes the object, through reflection.
-keep class * extends com.sun.jna.Structure {
    <init>(...);
    <fields>;
}
# And what the core calls back is an interface's one method, which JNA finds in the same way.
-keep interface * extends com.sun.jna.Callback { *; }

# The Kotlin half of rustls-platform-verifier, which has Android check a server's certificate:
# only Rust calls it, by name (the rule is the one in its README).
-keep,includedescriptorclasses class org.rustls.platformverifier.** { *; }

# The screen capture's helper, which Calls.kt asks for by the field's name (WebRTC has no other
# way to it), to have a still screen shown to who comes in later.
-keepclassmembers class org.webrtc.ScreenCapturerAndroid, livekit.org.webrtc.ScreenCapturerAndroid {
    *** surfaceTextureHelper;
}
