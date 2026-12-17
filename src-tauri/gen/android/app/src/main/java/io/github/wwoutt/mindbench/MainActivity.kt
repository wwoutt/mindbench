package io.github.wwoutt.mindbench

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.speech.RecognizerIntent
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import org.json.JSONObject

class MainActivity : TauriActivity() {
  private var web: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    web = webView
    webView.addJavascriptInterface(Speech(), "MindbenchSpeech")
  }

  /** Speaking instead of typing, with Android's own speech recognizer: no AI, and no
   *  microphone permission for Mindbench (the recognizer has its own). The text goes
   *  to `window.mindbenchHeard(text, error)` (src/mobile/speech.ts). */
  inner class Speech {
    @JavascriptInterface
    fun listen(language: String) {
      runOnUiThread {
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
          .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
          .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
        if (language.isNotBlank()) intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
        try {
          launchActivityForResult(intent) { result ->
            val text = if (result?.resultCode == Activity.RESULT_OK) {
              result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
            } else null
            heard(text ?: "", if (text == null) "cancelled" else "")
          }
        } catch (e: Exception) {
          heard("", "no-recognizer")
        }
      }
    }
  }

  private fun heard(text: String, error: String) {
    val js = "window.mindbenchHeard && window.mindbenchHeard(${JSONObject.quote(text)}, ${JSONObject.quote(error)})"
    web?.post { web?.evaluateJavascript(js, null) }
  }
}
