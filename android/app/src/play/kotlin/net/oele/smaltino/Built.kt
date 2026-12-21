package net.oele.smaltino

import net.oele.smaltino.ui.AndroidPlaceButton
import net.oele.smaltino.ui.PickedPhotos

/**
 * Google Play's build (Distribution.kt): no updater (Play brings newer versions), no "Stay
 * connected" (Play's devices have Google's push; UnifiedPush stays), Android's own photo
 * picker in the attach panel, no photo just taken offered above the box (it would need the
 * device's photos), Android's location button for sending one's place once, and
 * the community rules agreed to once per account, as the store asks.
 */
object Built : Distribution {
    override val name = "play"
    override val updates: Updates? = null
    override val staying: Staying? = null
    override val photos: PanelPhotos = PickedPhotos
    override val justTaken: JustTaken? = null
    override val placeButton: PlaceButton = AndroidPlaceButton
    override val asksRules = true
}
