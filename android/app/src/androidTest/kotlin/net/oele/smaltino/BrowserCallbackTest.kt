package net.oele.smaltino

import android.os.Build
import org.junit.Assert.assertEquals
import org.junit.Test

class BrowserCallbackTest {
    @Test
    fun aReleaseUsesOnlyAHandlerWhoseDomainAndroidCanVerify() {
        for (api in Build.VERSION_CODES.N..Build.VERSION_CODES.R) {
            assertEquals(BrowserCallback.privateScheme, BrowserCallback.forRelease(api) {
                error("Android API $api cannot report a verified domain")
            })
        }
        for (api in listOf(Build.VERSION_CODES.S, Build.VERSION_CODES.VANILLA_ICE_CREAM)) {
            assertEquals(BrowserCallback.privateScheme, BrowserCallback.forRelease(api) { false })
            assertEquals(BrowserCallback.appLink, BrowserCallback.forRelease(api) { true })
        }
    }
}
