package link.xtxp.app

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.work.WorkInfo
import androidx.work.WorkManager
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import link.xtxp.core.DocState
import link.xtxp.core.key
import link.xtxp.core.reason
import uniffi.xtxp_mobile.Attr
import uniffi.xtxp_mobile.Row

class DocumentViewModel(app: Application) : AndroidViewModel(app) {
    private val doc = Documents.get(app)
    private val schedule = SyncSchedule(app)

    val state: StateFlow<DocState> = doc.state

    /** True while WorkManager is merging. */
    val syncing: StateFlow<Boolean> = WorkManager.getInstance(app).let { work ->
        combine(SyncSchedule.ALL.map { work.getWorkInfosForUniqueWorkFlow(it) }) { all ->
            all.any { infos -> infos.any { it.state == WorkInfo.State.RUNNING } }
        }.stateIn(viewModelScope, SharingStarted.Eagerly, false)
    }

    private val _selected = MutableStateFlow<String?>(null)
    /** The element picked on the drawing or in the list, as `client:clock`. */
    val selected: StateFlow<String?> = _selected.asStateFlow()

    fun select(key: String?) {
        _selected.value = key?.ifEmpty { null }
    }

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 4)
    val messages: SharedFlow<String> = _messages

    init {
        viewModelScope.launch {
            doc.refresh()
            if (!state.value.offline) schedule.online()
        }
    }

    /**
     * While the app is on screen and online, hold a connection open to the
     * first remote, so edits from other muppets (the CLI, browsers) show as
     * they're made and the phone's drags reach them as fast. A dropped
     * connection reconnects with backoff. The screen runs this only while
     * it's started; WorkManager covers the background.
     */
    suspend fun followLive() {
        var backoff = 1_000L
        while (true) {
            if (state.value.offline) {
                delay(500)
                continue
            }
            val started = System.currentTimeMillis()
            val result = doc.follow()
            // Returns cleanly when paused; otherwise the connection dropped.
            if (result.isSuccess) {
                backoff = 1_000L
                delay(500)
                continue
            }
            if (System.currentTimeMillis() - started > 30_000) backoff = 1_000L
            delay(backoff)
            backoff = (backoff * 2).coerceAtMost(15_000L)
        }
    }

    /** `<`: offline stops merging both ways; tapping the pause sign comes back. */
    fun toggleOffline() = viewModelScope.launch {
        val offline = !state.value.offline
        doc.setOffline(offline).onFailure { _messages.emit(it.reason) }
        if (offline) schedule.offline() else schedule.online()
    }

    /** `+`: merge both ways now, online or offline. */
    fun merge() {
        schedule.mergeNow()
    }

    /** The element editor's Save. */
    fun editElement(row: Row, set: List<Attr>, remove: List<String>, text: String?) = viewModelScope.launch {
        doc.editElement(row, set, remove, text)
            .onSuccess { if (!state.value.offline) schedule.soon() }
            .onFailure { _messages.emit(it.reason) }
    }

    /** Shows a message from the drawing in the snackbar. */
    fun say(message: String) {
        _messages.tryEmit(message)
    }

    /** A drag on the drawing, in the element's parent's user units. */
    fun translate(key: String, dx: Double, dy: Double) = viewModelScope.launch {
        doc.translate(key, dx, dy)
            .onSuccess { if (!state.value.offline) schedule.soon() }
            .onFailure { _messages.emit(it.reason) }
    }

    private class LiveStep(val key: String, val transform: String, val done: Boolean)
    private val live = Channel<LiveStep>(Channel.UNLIMITED)

    init {
        // A drag's steps apply one at a time, in order. If the muppet falls
        // behind, it skips to the newest step of the same element: only the
        // last position matters, and the last step must win.
        viewModelScope.launch {
            for (first in live) {
                var step = first
                var done = step.done
                while (true) {
                    val next = live.tryReceive().getOrNull() ?: break
                    if (next.key != step.key) {
                        applyLive(step, done)
                        done = false
                    }
                    step = next
                    done = done || next.done
                }
                applyLive(step, done)
            }
        }
    }

    private suspend fun applyLive(step: LiveStep, done: Boolean) {
        doc.liveSet(step.key, "transform", step.transform, done)
            .onSuccess { if (done && !state.value.offline) schedule.soon() }
            .onFailure { if (done) _messages.emit(it.reason) }
    }

    /**
     * A move, scale or rotate on the drawing, while the finger is down and
     * when it lifts ([done]): the element's whole new `transform`.
     */
    fun setTransform(key: String, transform: String, done: Boolean) {
        live.trySend(LiveStep(key, transform, done))
    }

    fun addRemote(address: String) = viewModelScope.launch {
        doc.addRemote(address).onFailure { _messages.emit(it.reason) }
    }

    fun removeRemote(address: String) = viewModelScope.launch {
        doc.removeRemote(address).onFailure { _messages.emit(it.reason) }
    }
}
