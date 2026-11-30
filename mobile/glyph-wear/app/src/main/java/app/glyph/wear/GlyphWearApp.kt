package app.glyph.wear

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner

class GlyphWearApp : Application() {
    lateinit var remote: Remote
        private set

    override fun onCreate() {
        super.onCreate()
        remote = Remote(this)
        // Talk to the server only while Glyph is on screen (the tile asks on its own).
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = remote.setForeground(true)
            override fun onStop(owner: LifecycleOwner) = remote.setForeground(false)
        })
    }
}

val android.content.Context.remote: Remote get() = (applicationContext as GlyphWearApp).remote
