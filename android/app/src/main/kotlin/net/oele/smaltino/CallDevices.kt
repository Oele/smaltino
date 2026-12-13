package net.oele.smaltino

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.hardware.camera2.CameraManager
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat
import com.twilio.audioswitch.AudioDevice
import io.livekit.android.room.Room
import io.livekit.android.room.track.CameraPosition
import io.livekit.android.room.track.LocalVideoTrack
import io.livekit.android.room.track.video.CameraCapturerUtils
import io.livekit.android.util.flow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import livekit.org.webrtc.audio.JavaAudioDeviceModule

/** The id is for making a choice in this call, the name for showing it. */
data class CallDevice(val id: String, val name: String, val selected: Boolean)

// Two cameras on the same side of the phone, or two headsets of the same kind.
private fun List<CallDevice>.named(): List<CallDevice> {
    val counts = groupingBy { it.name }.eachCount()
    val numbers = mutableMapOf<String, Int>()
    return map { device ->
        val name = device.name
        if (counts[name] == 1) device else {
            val number = numbers.getOrDefault(name, 0) + 1
            numbers[name] = number
            device.copy(name = "$name $number")
        }
    }
}

/** Follows our own media connection on the main thread. Preferences last for this call only. */
internal class CallDevices(
    private val context: Context,
    private val scope: CoroutineScope,
    private val change: (CallState.() -> CallState) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val audio = context.getSystemService(AudioManager::class.java)
    private val cameras = context.getSystemService(CameraManager::class.java)
    private var room: Room? = null
    private var outputsChanged: ((List<AudioDevice>, AudioDevice?) -> Unit)? = null
    private val inputsChanged = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) = refreshInputs()
        override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>) = refreshInputs()
    }
    private val camerasChanged = object : CameraManager.AvailabilityCallback() {
        override fun onCameraAvailable(cameraId: String) = refreshCameras()
        override fun onCameraUnavailable(cameraId: String) = refreshCameras()
    }

    private fun allowed(permission: String) =
        ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED

    fun bind(own: Room) {
        room = own
        val listener: (List<AudioDevice>, AudioDevice?) -> Unit = { _, _ ->
            // LiveKit's audio thread can still have a callback queued after disconnect.
            scope.launch { if (room === own) refreshOutputs() }
        }
        own.audioSwitchHandler?.registerAudioDeviceChangeListener(listener)
        outputsChanged = listener
        audio?.registerAudioDeviceCallback(inputsChanged, main)
        refresh()
        // Start on the same camera when rejoining. This does not start capture.
        lastCamera?.let { own.videoTrackCaptureDefaults = own.videoTrackCaptureDefaults.copy(deviceId = it) }
    }

    fun refresh() {
        restoreOutput = preferredOutput
        refreshOutputs()
        refreshInputs(preferredInput)
    }

    fun unbind() {
        val own = room ?: return
        room = null
        outputsChanged?.let { own.audioSwitchHandler?.unregisterAudioDeviceChangeListener(it) }
        outputsChanged = null
        audio?.unregisterAudioDeviceCallback(inputsChanged)
        watchCamera(null)
        change {
            copy(outputs = emptyList(), microphones = emptyList(), speaker = false, speakerChoice = false)
        }
    }

    // AudioSwitch offers precisely the routes this call can use. Keep the hardware
    // names out of ids and do not let an old tap select another newly plugged device.
    private val outputIds = mutableMapOf<AudioDevice, String>()
    private var preferredOutput: AudioDevice? = null
    private var restoreOutput: AudioDevice? = null

    private fun refreshOutputs() {
        val switch = room?.audioSwitchHandler ?: return
        val devices = switch.availableAudioDevices.distinct()
        val chosen = switch.selectedAudioDevice
        // At connection time the list may still be empty. Ask once when it arrives.
        if (devices.isNotEmpty()) {
            val wanted = restoreOutput
            restoreOutput = null
            if (devices.none { it == preferredOutput }) preferredOutput = null
            if (wanted != null && wanted != chosen && wanted in devices) switch.selectDevice(wanted)
        }
        val choices = devices.map { device ->
            val name = when (device) {
                is AudioDevice.Speakerphone -> t("Loudspeaker")
                is AudioDevice.Earpiece -> t("Earpiece")
                is AudioDevice.WiredHeadset -> t("Wired headset")
                is AudioDevice.BluetoothHeadset -> device.name.takeUnless { it.isBlank() || it == "Bluetooth" }
                    ?: t("Bluetooth headset")
            }
            val id = outputIds.getOrPut(device) { outputIds.size.toString() }
            CallDevice(id, name, device == chosen)
        }.named()
        val choice = devices.any { it is AudioDevice.Speakerphone } && devices.any { it !is AudioDevice.Speakerphone }
        change { copy(outputs = choices, speaker = chosen is AudioDevice.Speakerphone, speakerChoice = choice) }
    }

    fun chooseOutput(id: String) {
        val switch = room?.audioSwitchHandler ?: return
        val device = switch.availableAudioDevices.firstOrNull { outputIds[it] == id } ?: return
        preferredOutput = device
        restoreOutput = null
        switch.selectDevice(device)
        // The checkmark follows LiveKit's callback, not the request.
    }

    fun speak(on: Boolean) {
        val switch = room?.audioSwitchHandler ?: return
        val wanted = switch.availableAudioDevices.firstOrNull { (it is AudioDevice.Speakerphone) == on } ?: return
        outputIds[wanted]?.let(::chooseOutput)
    }

    private var preferredInput: String? = null

    fun preferMicrophone(id: String) = refreshInputs(id)

    // WebRTC's preferred device is independent of mute. It gives no confirmation of
    // the actual route, and its Java wrapper requires a non-null device.
    fun refreshInputs(request: String? = null) {
        val own = room ?: return
        val module = own.lkObjects.audioDeviceModule as? JavaAudioDeviceModule
        val inputs = if (module != null && allowed(Manifest.permission.RECORD_AUDIO)) {
            try {
                audio?.getDevices(AudioManager.GET_DEVICES_INPUTS)?.toList().orEmpty()
            } catch (_: SecurityException) {
                emptyList()
            }
        } else emptyList()
        val offered = inputs.mapNotNull { device ->
            val name = when (device.type) {
                AudioDeviceInfo.TYPE_BUILTIN_MIC -> t("Built-in microphone")
                AudioDeviceInfo.TYPE_WIRED_HEADSET -> t("Wired headset")
                AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET ->
                    device.productName.toString().ifBlank { t("Bluetooth headset") }
                AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_ACCESSORY, AudioDeviceInfo.TYPE_USB_HEADSET ->
                    device.productName.toString().ifBlank { t("USB microphone") }
                AudioDeviceInfo.TYPE_LINE_ANALOG, AudioDeviceInfo.TYPE_LINE_DIGITAL -> t("Microphone")
                else -> return@mapNotNull null
            }
            device to name
        }
        val wanted = offered.firstOrNull { (device, _) -> device.id.toString() == request }?.first
        if (wanted != null && module != null) {
            try {
                module.setPreferredInputDevice(wanted)
                preferredInput = request
            } catch (_: RuntimeException) {
                // The device or permission can go away while the picker is open.
                preferredInput = null
            }
        }
        if (offered.none { (device, _) -> device.id.toString() == preferredInput }) preferredInput = null
        val choices = offered.map { (device, name) ->
            val id = device.id.toString()
            CallDevice(id, name, id == preferredInput)
        }.named()
        change { copy(microphones = choices) }
    }

    private var camera: LocalVideoTrack? = null
    private var cameraChanges: Job? = null
    private var lastCamera: String? = null

    fun watchCamera(track: LocalVideoTrack?) {
        if (track === camera) return
        cameraChanges?.cancel()
        if (camera != null) cameras?.unregisterAvailabilityCallback(camerasChanged)
        camera = track
        if (track == null) {
            change { copy(cameras = emptyList(), cameraChoice = false) }
            return
        }
        cameras?.registerAvailabilityCallback(camerasChanged, main)
        refreshCameras()
        // LiveKit updates the options only after the switch succeeds.
        cameraChanges = scope.launch {
            track::options.flow.collect { if (camera === track) refreshCameras() }
        }
    }

    private fun refreshCameras() {
        val track = camera ?: return
        val options = track.options
        val available = cameraPositions()
        val selected = options.deviceId ?: available.entries.firstOrNull { it.value == options.position }?.key
        if (selected != null && selected in available && selected != lastCamera) {
            lastCamera = selected
            room?.let { it.videoTrackCaptureDefaults = it.videoTrackCaptureDefaults.copy(deviceId = selected) }
        }
        val choices = available.map { (id, position) ->
            val name = when (position) {
                CameraPosition.FRONT -> t("Front camera")
                CameraPosition.BACK -> t("Back camera")
                null -> t("External camera")
            }
            CallDevice(id, name, id == selected)
        }.named()
        val choice = CameraPosition.FRONT in available.values && CameraPosition.BACK in available.values
        val facing = selected?.let { available[it] } ?: options.position
        change { copy(cameras = choices, cameraChoice = choice, backCamera = facing != CameraPosition.FRONT) }
    }

    private fun cameraPositions(): Map<String, CameraPosition?> {
        if (!allowed(Manifest.permission.CAMERA)) return emptyMap()
        // Use the enumerator LiveKit will actually switch with (including its Camera1 fallback).
        return runCatching {
            val enumerator = CameraCapturerUtils.createCameraEnumerator(context)
            enumerator.deviceNames.associateWith { id ->
                when {
                    enumerator.isFrontFacing(id) -> CameraPosition.FRONT
                    enumerator.isBackFacing(id) -> CameraPosition.BACK
                    else -> null
                }
            }
        }.getOrDefault(emptyMap())
    }

    fun chooseCamera(id: String) {
        val track = camera ?: return
        if (id == track.options.deviceId || id !in cameraPositions()) return
        try {
            track.switchCamera(deviceId = id)
        } catch (_: RuntimeException) {
            // A removed camera must not leave the checkmark on a failed choice.
            refreshCameras()
        }
    }

    fun turnCamera() {
        val track = camera ?: return
        val opposite = if (track.options.position == CameraPosition.FRONT) CameraPosition.BACK else CameraPosition.FRONT
        cameraPositions().entries.firstOrNull { it.value == opposite }?.let { chooseCamera(it.key) }
    }
}
