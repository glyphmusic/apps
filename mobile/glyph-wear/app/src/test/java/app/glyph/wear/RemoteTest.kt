package app.glyph.wear

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteTest {
    private fun live(id: String, online: Boolean = true, available: Boolean = true, playing: Boolean = false, pos: Long = 0, dur: Long? = 200_000, at: Long = 0) =
        Live(Output(Device(id, name = id), online, PlayState(playing = playing, positionMs = pos, durationMs = dur, available = available, volume = 0.5f)), at)

    @Test
    fun positionRunsOnOnlyWhilePlaying() {
        assertEquals(15_000, live("a", playing = true, pos = 10_000, at = 1_000).positionMs(now = 6_000))
        assertEquals(10_000, live("a", playing = false, pos = 10_000, at = 1_000).positionMs(now = 6_000))
        // Never past the end of the song.
        assertEquals(200_000, live("a", playing = true, pos = 199_000, at = 0).positionMs(now = 60_000))
    }

    @Test
    fun controllableDevicesComeFirst() {
        val sorted = listOf(
            live("offline", online = false),
            live("jam", available = false, playing = true),
            live("paused"),
            live("playing", playing = true),
        ).sortedWith(Remote.DEVICE_ORDER).map { it.output.device.id }
        assertEquals(listOf("playing", "paused", "jam", "offline"), sorted)
    }

    @Test
    fun commandsMatchTheServer() {
        assertEquals("""{"action":"play"}""", Command.Play.json().toString())
        assertEquals("""{"action":"previous"}""", Command.Previous.json().toString())
        assertEquals("""{"action":"volume","volume":1.0}""", Command.Volume(1.4f).json().toString())
        assertEquals("""{"action":"seek","position_ms":5000}""", Command.Seek(5_000).json().toString())
    }

    @Test
    fun readsServerAnswers() {
        val poll = json.decodeFromString<Poll>(
            """{"devices":[{"device":{"id":"d1","name":"Pixel","platform":"android","created_at":1,"last_seen":2,"current":false,"approximate_location":"DE"},
               "online":true,"state":{"acknowledgements":true,"track":{"id":"x","source":"youtube","title":"T","artist":"A","explicit":true},
               "playing":true,"position_ms":5,"duration_ms":10,"volume":0.3,"available":true}}],"commands":[],"deliveries":[]}"""
        )
        val o = poll.devices.single()
        assertEquals("Pixel", o.device.name)
        assertEquals("T", o.state.track?.title)
        assertTrue(o.state.playing)
        val login = json.decodeFromString<LoginPoll>("""{"status":"pending"}""")
        assertEquals("pending", login.status)
        assertFalse(login.session != null)
    }

    @Test
    fun watchReportsItselfAsNotPlayable() {
        assertFalse(Api.WATCH_STATE.available)
        assertEquals(0f, Api.WATCH_STATE.volume)
    }
}
