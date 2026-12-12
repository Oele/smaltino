package net.oele.smaltino

import net.oele.smaltino.ui.AndroidPlaceButton
import net.oele.smaltino.ui.PickedPhotos

/**
 * Google Play's build (Distribution.kt): no updater (Play brings newer versions), no "Stay
 * connected" (Play's devices have Google's push; UnifiedPush stays), Android's own photo
 * picker in the attach panel, and Android's location button for sending one's place once.
 */
object Built : Distribution {
    override val name = "play"
    override val updates: Updates? = null
    override val staying: Staying? = null
    override val photos: PanelPhotos = PickedPhotos
    override val placeButton: PlaceButton = AndroidPlaceButton
}
