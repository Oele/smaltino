package net.oele.smaltino

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.verify.domain.DomainVerificationManager
import android.content.pm.verify.domain.DomainVerificationUserState
import android.net.Uri
import android.os.Build

/** The redirect and public client URI used together for one browser sign-in. */
internal data class BrowserCallback(val redirect: String, val clientUri: String) {
    // Match the exact registered URI before the response query. A fragment is never part of it.
    fun matches(address: String) = address.startsWith("$redirect?") && '#' !in address

    companion object {
        private const val HOST = "links.smaltino.org"
        val appLink = BrowserCallback("https://$HOST/oauth", "https://smaltino.org/")
        val privateScheme = BrowserCallback("${BuildConfig.OAUTH_SCHEME}:/oauth", BuildConfig.HOME)

        fun forDevice(context: Context): BrowserCallback {
            if (BuildConfig.DEBUG) return privateScheme
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val manager = context.getSystemService(DomainVerificationManager::class.java)
                val state = try {
                    manager?.getDomainVerificationUserState(context.packageName)
                } catch (_: PackageManager.NameNotFoundException) {
                    null
                }
                if (state?.isLinkHandlingAllowed != true ||
                    state.hostToStateMap[HOST] != DomainVerificationUserState.DOMAIN_STATE_VERIFIED
                ) return privateScheme
            }
            // On older devices the default handler is the public check available to us.
            // Also respect the user's choice of another handler on newer devices.
            val link = Intent(Intent.ACTION_VIEW, Uri.parse(appLink.redirect)).addCategory(Intent.CATEGORY_BROWSABLE)
            return if (link.resolveActivity(context.packageManager)?.packageName == context.packageName) appLink else privateScheme
        }
    }
}
