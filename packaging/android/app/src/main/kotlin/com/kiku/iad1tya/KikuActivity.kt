package com.kiku.iad1tya

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Bundle
import android.view.inputmethod.EditorInfo
import android.os.CancellationSignal
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import androidx.credentials.CredentialManager
import androidx.credentials.CustomCredential
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetCredentialResponse
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialException
import androidx.credentials.exceptions.NoCredentialException
import com.google.android.libraries.identity.googleid.GetSignInWithGoogleOption
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential
import org.holool.gpui.GpuiActivity
import java.io.File
import java.util.concurrent.Executors

class KikuActivity : GpuiActivity() {
    override fun nativeLibraryName() = "kiku"

    private val debuggable get() = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (debuggable) registerReceiver(testIme, IntentFilter(TEST_IME), Context.RECEIVER_EXPORTED)
        getSystemService(ConnectivityManager::class.java)?.registerDefaultNetworkCallback(network)
    }

    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(n: Network) { KikuNative.online(); wake() }
    }

    override fun onDestroy() {
        runCatching { getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(network) }
        if (debuggable) runCatching { unregisterReceiver(testIme) }
        super.onDestroy()
    }

    private val testIme = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val ic = window.decorView.findFocus()?.onCreateInputConnection(EditorInfo()) ?: return
            val text = intent.getStringExtra("text") ?: ""
            when (intent.getStringExtra("op")) {
                "compose" -> ic.setComposingText(text, 1)
                "commit" -> ic.commitText(text, 1)
                "finish" -> ic.finishComposingText()
                "delete" -> ic.deleteSurroundingText(text.toIntOrNull() ?: 1, 0)
                "action" -> ic.performEditorAction(EditorInfo.IME_ACTION_UNSPECIFIED)
            }
        }
    }

    fun deviceName(): String {
        val maker = Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
        val model = Build.MODEL
        return if (model.startsWith(maker, ignoreCase = true)) model else "$maker $model"
    }

    fun launchEnv(): String? = if (debuggable) intent?.getStringExtra("env") else null

    fun spellAvailable(): Boolean = Spelling.available(applicationContext)
    fun spellCheck(text: String): Array<String> = Spelling.check(applicationContext, text)

    fun hasPlayServices(): Boolean = runCatching { packageManager.getPackageInfo("com.google.android.gms", 0); true }.getOrDefault(false)

    private var signIn: CancellationSignal? = null

    fun googleSignIn(nonce: String) {
        runOnUiThread {
            signIn?.cancel()
            val cancel = CancellationSignal().also { signIn = it }
            val option = GetSignInWithGoogleOption.Builder(BuildConfig.GOOGLE_SERVER_CLIENT_ID).setNonce(nonce).build()
            val request = GetCredentialRequest.Builder().addCredentialOption(option).build()
            CredentialManager.create(this).getCredentialAsync(this, request, cancel, Executors.newSingleThreadExecutor(),
                object : androidx.credentials.CredentialManagerCallback<GetCredentialResponse, GetCredentialException> {
                    override fun onResult(result: GetCredentialResponse) {
                        val c = result.credential
                        if (c is CustomCredential && c.type == GoogleIdTokenCredential.TYPE_GOOGLE_ID_TOKEN_CREDENTIAL) {
                            KikuNative.google(GoogleIdTokenCredential.createFrom(c.data).idToken, null)
                        } else KikuNative.google(null, "unexpected credential ${c.type}")
                        wake()
                    }
                    override fun onError(e: GetCredentialException) {
                        KikuNative.google(null, when (e) {
                            is GetCredentialCancellationException -> "cancelled"
                            is NoCredentialException -> "unavailable"
                            else -> if (e.type.contains("NO_CREDENTIAL") || e.type.contains("PROVIDER_CONFIGURATION")) "unavailable" else (e.message ?: e.type)
                        })
                        wake()
                    }
                })
        }
    }

    override fun openWithSystem(path: String) {
        runOnUiThread {
            runCatching {
                val file = File(path)
                val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
                val type = when (file.extension.lowercase()) {
                    "xml" -> "application/xml"; "md" -> "text/markdown"
                    else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
                }
                val send = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
                    .putExtra(Intent.EXTRA_TITLE, file.name).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                startActivity(Intent.createChooser(send, null))
            }.onFailure { android.util.Log.w("Kiku", "share failed: $it") }
        }
    }

    fun cancelGoogleSignIn() { runOnUiThread { signIn?.cancel(); signIn = null } }

    fun scanQr(downloading: String, failed: String) {
        runOnUiThread {
            runCatching {
                val opts = com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions.Builder()
                    .setBarcodeFormats(com.google.mlkit.vision.barcode.common.Barcode.FORMAT_QR_CODE)
                    .enableAutoZoom()
                    .build()
                val scanner = com.google.mlkit.vision.codescanner.GmsBarcodeScanning.getClient(this, opts)
                scanner.startScan()
                    .addOnSuccessListener { barcode ->
                        val raw = barcode.rawValue?.trim() ?: return@addOnSuccessListener
                        val uri = if (raw.startsWith("quietmd://") || raw.startsWith("kiku://")) {
                            android.net.Uri.parse(raw)
                        } else {
                            android.net.Uri.parse("quietmd://open?view=sync&connect=${android.net.Uri.encode(raw)}")
                        }
                        onNewIntent(Intent(Intent.ACTION_VIEW, uri))
                    }
                    .addOnFailureListener { e ->
                        val msg = if (e.message?.contains("Waiting for", ignoreCase = true) == true) downloading else failed
                        android.widget.Toast.makeText(this, msg, android.widget.Toast.LENGTH_LONG).show()
                    }
            }.onFailure {
                android.widget.Toast.makeText(this, failed, android.widget.Toast.LENGTH_LONG).show()
            }
        }
    }
}

private const val TEST_IME = "com.kiku.iad1tya.TEST_IME"

object KikuNative {
    @JvmStatic external fun google(idToken: String?, error: String?)
    @JvmStatic external fun online()
}
