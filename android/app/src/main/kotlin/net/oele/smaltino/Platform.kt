package net.oele.smaltino

import android.content.Context
import android.os.Build
import okhttp3.OkHttpClient

/**
 * What the Rust core needs from Android before its first request. `android` in
 * crates/smaltino-ffi/src/lib.rs is the other end.
 */
object Platform {
    init {
        // The library the generated bindings call into as well; they find it loaded.
        System.loadLibrary("smaltino_ffi")
        // Servers on plain HTTP elsewhere than on the device, and pictures from one on it: in
        // the builds that are tried against the lab servers and the tests' own, and never in a
        // release build, which takes HTTPS only (the core's transport.rs and outside.rs).
        // Before the core's first client, as [userAgent] is.
        allowPlainHttp(BuildConfig.TESTED)
    }

    /**
     * How the app names itself in every request it makes, the core's and its own: its
     * versionCode and the system's version, as in `smaltino/1351 (Android 15)`, so that a
     * server's log tells it from other apps (docs/PRODLOG.md). The core is told as this
     * object is first used, which is [init], before the core's first client.
     */
    val userAgent: String = nameTheApp(BuildConfig.VERSION_CODE.toString(), Build.VERSION.RELEASE)

    /**
     * Call once, when the app starts.
     *
     * - [context]: through it the core has the system check a server's certificate. Without
     *   this call the first connection to an `https` address fails inside the core.
     * - [log]: what of the core's log goes to Android's, as a filter such as
     *   `warn,matrix_sdk::event_cache=trace`; empty for warnings and errors.
     */
    @JvmStatic
    external fun init(context: Context, log: String)

    /**
     * OkHttp for what the app asks for itself, outside the core: map tiles (ui/Map.kt) and
     * a call's connection to its media server (Calls.kt). Every request names the app as
     * [userAgent]. One client, so that they share its connections.
     */
    val http: OkHttpClient by lazy {
        OkHttpClient.Builder()
            .addInterceptor { chain -> chain.proceed(chain.request().newBuilder().header("User-Agent", userAgent).build()) }
            .build()
    }
}
