package net.oele.smaltino

import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext

/**
 * Does [work] to its end, whoever breaks off the coroutine it is done in. LiveKit's `debounce`
 * calls this in the place of the work itself, since the build puts it there (UnbrokenOffers in
 * app/build.gradle.kts, which says why); nothing else does.
 */
@Suppress("unused")
suspend fun unbroken(work: suspend (Any?) -> Any?, of: Any?): Any? = withContext(NonCancellable) { work(of) }
