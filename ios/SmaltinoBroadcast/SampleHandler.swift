import LiveKit

/// What iOS starts when the user chooses smaltino in its "Screen Broadcast" picker (offered
/// by the call's "Show your screen", or in Control Center under the screen recording button):
/// a small process of its own, which gets the device's screen as it is drawn, whatever app is
/// on it, for as long as the broadcast lasts (the red mark in the status bar says so).
///
/// It is LiveKit's `LKSampleHandler` as it is: it hands each picture on to the app, through a
/// socket in the app group's folder (`group.net.oele.smaltino`), and the app sends it to the
/// call as its screen, encrypted as the camera is (ios/CallMedia/CallSession.swift). Started,
/// it tells the app (a Darwin notification), which then takes the pictures; stopped by iOS's
/// own controls, it tells the app too, which takes the screen out of the call; and it stops
/// when the app asks (the call's "Stop showing your screen", or the call left) or the app
/// stops taking the pictures. No core, no stores: it knows nothing of the call.
///
/// Its log ("LKSampleHandler", subsystem io.livekit.sdk) is for Console.app with the device
/// attached.
final class SampleHandler: LKSampleHandler, @unchecked Sendable {
    override var enableLogging: Bool { true }
}
