package dev.incular.media

import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.view.Surface
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Turns a decoder's frames into RGB ones. Decoders write YUV in layouts of their own, which only GL
 * can read everywhere, so each frame is drawn once into the output, on a thread of its own.
 * [onFrame] is called on the main thread when the output has a new frame.
 */
internal class VideoTexture(private val onFrame: () -> Unit) {
    /** Where the decoder writes to. */
    val input: Surface

    private val thread = HandlerThread("incular-video").apply { start() }
    private val gl = Handler(thread.looper)
    private val main = Handler(Looper.getMainLooper())
    private val texture = SurfaceTexture(false)
    private val frame = Runnable { onFrame() }

    // The rest belongs to the thread.
    private var display: EGLDisplay = EGL14.EGL_NO_DISPLAY
    private var context: EGLContext = EGL14.EGL_NO_CONTEXT
    private var config: EGLConfig? = null
    private var idle: EGLSurface = EGL14.EGL_NO_SURFACE
    private var output: EGLSurface = EGL14.EGL_NO_SURFACE
    private var width = 0
    private var height = 0
    private var name = 0
    private var transform = 0
    private var hasFrame = false
    private val matrix = FloatArray(16)

    init {
        input = Surface(texture)
        gl.post { start() }
        texture.setOnFrameAvailableListener({
            // Always taken, or the decoder waits for a free buffer.
            texture.updateTexImage()
            hasFrame = true
            draw()
        }, gl)
    }

    fun setOutput(surface: Surface, width: Int, height: Int) {
        gl.post {
            releaseOutput()
            output = EGL14.eglCreateWindowSurface(display, config, surface, intArrayOf(EGL14.EGL_NONE), 0)
            surface.release()
            this.width = width
            this.height = height
            // The frame shown before, for a paused video.
            if (hasFrame) draw()
        }
    }

    fun release() {
        main.removeCallbacks(frame)
        gl.post {
            releaseOutput()
            texture.release()
            input.release()
            EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
            EGL14.eglDestroySurface(display, idle)
            EGL14.eglDestroyContext(display, context)
            EGL14.eglReleaseThread()
        }
        thread.quitSafely()
    }

    private fun start() {
        display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        EGL14.eglInitialize(display, null, 0, null, 0)
        val configs = arrayOfNulls<EGLConfig>(1)
        val attributes = intArrayOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
            EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT or EGL14.EGL_PBUFFER_BIT,
            EGL14.EGL_NONE,
        )
        EGL14.eglChooseConfig(display, attributes, 0, configs, 0, 1, IntArray(1), 0)
        config = configs[0]
        val version = intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE)
        context = EGL14.eglCreateContext(display, config, EGL14.EGL_NO_CONTEXT, version, 0)
        val pixel = intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE)
        idle = EGL14.eglCreatePbufferSurface(display, config, pixel, 0)
        EGL14.eglMakeCurrent(display, idle, idle, context)

        val program = GLES20.glCreateProgram()
        for ((type, source) in listOf(GLES20.GL_VERTEX_SHADER to VERTEX, GLES20.GL_FRAGMENT_SHADER to FRAGMENT)) {
            val shader = GLES20.glCreateShader(type)
            GLES20.glShaderSource(shader, source)
            GLES20.glCompileShader(shader)
            GLES20.glAttachShader(program, shader)
        }
        GLES20.glLinkProgram(program)
        GLES20.glUseProgram(program)
        transform = GLES20.glGetUniformLocation(program, "transform")
        val corners = ByteBuffer.allocateDirect(8 * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
        corners.put(floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, 1f, 1f)).position(0)
        val corner = GLES20.glGetAttribLocation(program, "corner")
        GLES20.glEnableVertexAttribArray(corner)
        GLES20.glVertexAttribPointer(corner, 2, GLES20.GL_FLOAT, false, 0, corners)

        val names = IntArray(1)
        GLES20.glGenTextures(1, names, 0)
        name = names[0]
        texture.attachToGLContext(name)
        for (side in intArrayOf(GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_TEXTURE_WRAP_T)) {
            GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, side, GLES20.GL_CLAMP_TO_EDGE)
        }
        for (filter in intArrayOf(GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_TEXTURE_MAG_FILTER)) {
            GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, filter, GLES20.GL_LINEAR)
        }
    }

    private fun draw() {
        if (output == EGL14.EGL_NO_SURFACE) return
        EGL14.eglMakeCurrent(display, output, output, context)
        texture.getTransformMatrix(matrix)
        GLES20.glUniformMatrix4fv(transform, 1, false, matrix, 0)
        GLES20.glViewport(0, 0, width, height)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        // The picture goes to a queue, not a screen: nothing to wait for.
        EGL14.eglSwapInterval(display, 0)
        if (EGL14.eglSwapBuffers(display, output)) {
            main.removeCallbacks(frame)
            main.post(frame)
        }
    }

    private fun releaseOutput() {
        if (output != EGL14.EGL_NO_SURFACE) {
            EGL14.eglMakeCurrent(display, idle, idle, context)
            EGL14.eglDestroySurface(display, output)
            output = EGL14.EGL_NO_SURFACE
        }
    }

    private companion object {
        const val VERTEX = """
            attribute vec2 corner;
            uniform mat4 transform;
            varying vec2 place;
            void main() {
                gl_Position = vec4(corner, 0.0, 1.0);
                place = (transform * vec4(corner * 0.5 + 0.5, 0.0, 1.0)).xy;
            }
        """
        const val FRAGMENT = """
            #extension GL_OES_EGL_image_external : require
            precision mediump float;
            uniform samplerExternalOES frame;
            varying vec2 place;
            void main() {
                gl_FragColor = vec4(texture2D(frame, place).rgb, 1.0);
            }
        """
    }
}
