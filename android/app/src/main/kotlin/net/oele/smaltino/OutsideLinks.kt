package net.oele.smaltino

import android.net.Uri
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * Links into Matrix that come from outside the app, from another app or a web page: a
 * `matrix:` URI (the Matrix spec's scheme, `matrix:r/pottery:example.org`); a matrix.to link,
 * where the user lets the app open those (Android's "Open by default", which the settings
 * explain: ui/Account.kt, `MatrixLinks`); the project's own `https://links.smaltino.org/#/…`
 * (the same as matrix.to's, verified for the distributed build: src/official). Each waits
 * here until an account's rooms are on screen, through a sign-in where one comes first, and
 * is then followed once, as a link in a message is (MainActivity.kt, `follow`). As the web's
 * outsideLink.ts and iOS's OutsideLinks.swift.
 */
object OutsideLinks {
    /** The link that waits to be followed. */
    val waiting = MutableStateFlow<String?>(null)

    /**
     * Whether `address` is such a link, rather than the browser coming back from a server's
     * sign-in page (BrowserCallback.kt), which comes the same way: to links.smaltino.org too,
     * but at /oauth, and with no fragment of matrix.to's kind.
     */
    fun isOne(address: Uri): Boolean = when (address.scheme) {
        "matrix" -> true
        "https" -> address.fragment?.startsWith("/") == true && when (address.host) {
            "matrix.to" -> true
            "links.smaltino.org" -> address.path.isNullOrEmpty() || address.path == "/"
            else -> false
        }
        else -> false
    }
}
