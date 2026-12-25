package dev.incular.media

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.Surface
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import dev.incular.IncularNative

/**
 * The players behind `VideoPlayerController` and `AudioPlayer`, called by `incular-android` (`src/shell/media.rs`) on
 * the main thread. Times are milliseconds.
 */
internal object MediaPlayers {
    private val players = HashMap<Long, MediaPlayer>()

    /** [headers] has a name and a value per line, in turn. */
    @JvmStatic fun create(context: Context, id: Long, uri: String, headers: String, mimeType: String?, mixWithOthers: Boolean, isVideo: Boolean) {
        players[id] = MediaPlayer(context, id, uri, headers, mimeType, mixWithOthers, isVideo)
    }

    /** Where to draw the picture, [width] by [height] pixels large. */
    @JvmStatic fun setOutput(id: Long, surface: Surface, width: Int, height: Int) {
        players[id]?.picture?.setOutput(surface, width, height)
    }

    @JvmStatic fun play(id: Long) { players[id]?.player?.play() }

    @JvmStatic fun pause(id: Long) { players[id]?.player?.pause() }

    @JvmStatic fun seekTo(id: Long, position: Long) { players[id]?.player?.seekTo(position) }

    @JvmStatic fun setLooping(id: Long, looping: Boolean) {
        players[id]?.player?.repeatMode = if (looping) Player.REPEAT_MODE_ALL else Player.REPEAT_MODE_OFF
    }

    @JvmStatic fun setVolume(id: Long, volume: Float) { players[id]?.player?.volume = volume }

    @JvmStatic fun setSpeed(id: Long, speed: Float) {
        players[id]?.player?.playbackParameters = PlaybackParameters(speed)
    }

    @JvmStatic fun release(id: Long) {
        players.remove(id)?.release()
        keepScreenOn()
    }

    /** The screen stays on while a picture plays, and may turn off for sound alone. */
    fun keepScreenOn() {
        IncularNative.input?.keepScreenOn = players.values.any { it.player.isPlaying && it.hasPicture }
    }

    /** [event] is one of [MediaPlayer]'s; it uses the other arguments as documented there. */
    @JvmStatic external fun nativeEvent(id: Long, event: Int, time: Long, width: Int, height: Int, message: String?)
}

@OptIn(UnstableApi::class)
private class MediaPlayer(
    context: Context,
    private val id: Long,
    uri: String,
    headers: String,
    mimeType: String?,
    mixWithOthers: Boolean,
    isVideo: Boolean,
) : Player.Listener {
    val player: ExoPlayer
    var hasPicture = false
        private set
    /** None for a sound. */
    val picture = if (isVideo) VideoTexture { MediaPlayers.nativeEvent(id, FRAME, 0, 0, 0, null) } else null

    private val handler = Handler(Looper.getMainLooper())
    private val screen = context.resources.displayMetrics
    private var initialized = false
    private var buffering = false
    private var buffered = -1L
    private val report = object : Runnable {
        override fun run() {
            reportPosition()
            handler.postDelayed(this, POSITION_INTERVAL)
        }
    }

    init {
        val http = DefaultHttpDataSource.Factory().setAllowCrossProtocolRedirects(true)
        if (headers.isNotEmpty()) {
            http.setDefaultRequestProperties(headers.split('\n').chunked(2).associate { it[0] to it[1] })
        }
        val sources = DefaultMediaSourceFactory(DefaultDataSource.Factory(context, http))
        player = ExoPlayer.Builder(context).setMediaSourceFactory(sources).build()
        val audio = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(if (isVideo) C.AUDIO_CONTENT_TYPE_MOVIE else C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()
        player.setAudioAttributes(audio, !mixWithOthers)
        player.addListener(this)
        if (picture != null) {
            player.setVideoSurface(picture.input)
        } else {
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_VIDEO, true)
                .build()
        }
        player.setMediaItem(MediaItem.Builder().setUri(uri).setMimeType(mimeType).build())
        player.prepare()
    }

    fun release() {
        handler.removeCallbacksAndMessages(null)
        player.release()
        picture?.release()
    }

    /** Posted, as the player may tell of a change while Rust is still in the call that made it. */
    private fun send(event: Int, time: Long = 0, width: Int = 0, height: Int = 0, message: String? = null) {
        handler.post { MediaPlayers.nativeEvent(id, event, time, width, height, message) }
    }

    private fun reportPosition() {
        send(POSITION, time = player.currentPosition.coerceAtLeast(0))
        if (player.bufferedPosition != buffered) {
            buffered = player.bufferedPosition
            send(BUFFERED, time = buffered.coerceAtLeast(0))
        }
    }

    private fun setBuffering(now: Boolean) {
        if (buffering != now) {
            buffering = now
            send(if (now) BUFFERING else BUFFERED_ENOUGH)
        }
    }

    override fun onPlaybackStateChanged(state: Int) {
        when (state) {
            Player.STATE_BUFFERING -> setBuffering(true)
            Player.STATE_READY -> {
                setBuffering(false)
                if (!initialized) {
                    initialized = true
                    // Unknown for a live stream.
                    send(INITIALIZED, time = player.duration.takeIf { it != C.TIME_UNSET } ?: 0)
                }
                reportPosition()
            }
            Player.STATE_ENDED -> {
                setBuffering(false)
                send(COMPLETED)
            }
        }
    }

    /** The size comes before the first frame, turned upright. Pixels that are not square widen it. */
    override fun onVideoSizeChanged(size: VideoSize) {
        if (size.width > 0 && size.height > 0) {
            hasPicture = true
            MediaPlayers.keepScreenOn()
            val width = Math.round(size.width * size.pixelWidthHeightRatio)
            send(SIZE, time = maxOf(screen.widthPixels, screen.heightPixels).toLong(), width = width, height = size.height)
        }
    }

    override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
        if (reason != Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST) {
            send(if (playWhenReady) PLAYING else PAUSED)
        }
    }

    override fun onIsPlayingChanged(isPlaying: Boolean) {
        MediaPlayers.keepScreenOn()
        handler.removeCallbacks(report)
        if (isPlaying) handler.post(report) else if (initialized) reportPosition()
    }

    override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
        if (initialized) reportPosition()
    }

    override fun onPlayerError(error: PlaybackException) {
        setBuffering(false)
        if (error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) {
            // Paused for too long: a live stream goes on from now.
            player.seekToDefaultPosition()
            player.prepare()
        } else {
            val cause = error.cause?.message?.let { ": $it" } ?: ""
            send(FAILED, message = error.errorCodeName + cause)
        }
    }

    /** `Event` in `src/shell/media.rs`. */
    private companion object {
        /** Ready to play, [time] long. */
        const val INITIALIZED = 0
        /** The picture's size; [time] is the length of the screen's longer side. */
        const val SIZE = 1
        const val FRAME = 2
        const val POSITION = 3
        /** Loaded up to [time]. */
        const val BUFFERED = 4
        const val BUFFERING = 5
        const val BUFFERED_ENOUGH = 6
        const val PLAYING = 7
        const val PAUSED = 8
        const val COMPLETED = 9
        const val FAILED = 10

        const val POSITION_INTERVAL = 100L
    }
}
