package com.mawj.rust;

import android.content.Context;
import android.speech.tts.TextToSpeech;
import java.util.Locale;

/** Reads words aloud with the tablet's own voice. The system answers only to a Java class. */
public final class Voice {
    private static TextToSpeech voice;
    private static boolean ready;
    private static String waiting;

    private Voice() {}

    /** An empty text is silence. */
    public static synchronized void say(Context from, String text) {
        if (voice == null) {
            if (text.isEmpty()) return;
            waiting = text;
            voice = new TextToSpeech(from.getApplicationContext(), state -> began(state == TextToSpeech.SUCCESS));
            return;
        }
        waiting = null;
        if (text.isEmpty()) {
            voice.stop();
        } else if (ready) {
            speak(text);
        } else {
            waiting = text;
        }
    }

    private static synchronized void began(boolean well) {
        ready = well && voice.setLanguage(new Locale("ar")) >= TextToSpeech.LANG_AVAILABLE;
        if (ready && waiting != null) speak(waiting);
        waiting = null;
    }

    private static void speak(String text) {
        // The voice takes no more than some thousands of letters at a time.
        int how = TextToSpeech.QUEUE_FLUSH, most = Math.min(3000, TextToSpeech.getMaxSpeechInputLength());
        for (int at = 0; at < text.length(); at += most) {
            voice.speak(text.substring(at, Math.min(text.length(), at + most)), how, null, "mawj");
            how = TextToSpeech.QUEUE_ADD;
        }
    }
}
