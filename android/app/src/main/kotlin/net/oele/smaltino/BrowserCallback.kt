package net.oele.smaltino

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.verify.domain.DomainVerificationManager
import android.content.pm.verify.domain.DomainVerificationUserState
import android.net.Uri
import android.os.Build
import androidx.annotation.ChecksSdkIntAtLeast

/** The redirect and public client URI used together for one browser sign-in. */
internal data class BrowserCallback(val redirect: String, val clientUri: String) {
    // MAS can end an OAuth response with an empty fragment delimiter.
    fun matches(address: String) = address.startsWith("$redirect?") && address.substringAfter('#', "").isEmpty()

    companion object {
        private const val HOST = "links.smaltino.org"
        val appLink = BrowserCallback("https://$HOST/oauth", "https://smaltino.org/")
        val privateScheme = BrowserCallback("${BuildConfig.OAUTH_SCHEME}:/oauth", BuildConfig.HOME)

        fun forDevice(context: Context): BrowserCallback {
            if (BuildConfig.DEBUG) return privateScheme
            return forRelease(Build.VERSION.SDK_INT) {
                val manager = context.getSystemService(DomainVerificationManager::class.java)
                val state = try {
                    manager?.getDomainVerificationUserState(context.packageName)
                } catch (_: PackageManager.NameNotFoundException) {
                    null
                }
                if (state?.isLinkHandlingAllowed != true ||
                    state.hostToStateMap[HOST] != DomainVerificationUserState.DOMAIN_STATE_VERIFIED
                ) return@forRelease false

                val link = Intent(Intent.ACTION_VIEW, Uri.parse(appLink.redirect)).addCategory(Intent.CATEGORY_BROWSABLE)
                link.resolveActivity(context.packageManager)?.packageName == context.packageName
            }
        }

        // Before Android 12 a manually chosen default looks the same as a verified handler.
        @ChecksSdkIntAtLeast(api = Build.VERSION_CODES.S, lambda = 1)
        internal fun forRelease(api: Int, verifiedHandler: () -> Boolean): BrowserCallback =
            if (api >= Build.VERSION_CODES.S && verifiedHandler()) appLink else privateScheme
    }
}
