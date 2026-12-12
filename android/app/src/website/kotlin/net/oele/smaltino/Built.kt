package net.oele.smaltino

import net.oele.smaltino.ui.RecentPhotos

/**
 * The build on the project's own site (Distribution.kt): it offers its newer versions itself
 * (Updater.kt), stays connected where there is no push if asked to (StayConnected.kt), shows
 * the device's recent photos in the attach panel (RecentPhotos.kt), and asks for the place
 * as the location sheet opens.
 */
object Built : Distribution {
    override val name = "website"
    override val updates: Updates = Updater
    override val staying: Staying = StayConnected
    override val photos: PanelPhotos = RecentPhotos
    override val placeButton: PlaceButton? = null
}
