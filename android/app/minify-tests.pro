# For the tests' own APK, where they run against the build type `minified` (build.gradle.kts).
# Nothing is taken out of it or renamed; R8 reads it only to fit it to the app.

# What test libraries mention and Android has not, or only a later one (JUnit's, Espresso's and
# the accessibility checks' own optional parts): no test comes there.
-dontwarn **
