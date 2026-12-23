package com.mawj.rust;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.speech.RecognizerIntent;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;

/**
 * The system hands a picked file, or words that were spoken, only to a Java class. This one asks for
 * them, puts them into the app's folder and leaves. Everything else is Rust. It writes «file» first and «done» last.
 */
public final class PickActivity extends Activity {
    private static final long MOST = 32L << 20;

    @Override
    protected void onCreate(Bundle before) {
        super.onCreate(before);
        if (before != null) return;
        try {
            String what = getIntent().getStringExtra("what");
            if ("speech".equals(what)) {
                startActivityForResult(new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ar-SA"), 2);
            } else {
                startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image".equals(what) ? "image/*" : "*/*"), 1);
            }
        } catch (RuntimeException e) {
            // There is nothing on this tablet that can do it.
            mark("none");
            finished();
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == 2) {
            ArrayList<String> said = result == RESULT_OK && data != null ? data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS) : null;
            if (said != null && !said.isEmpty()) {
                try (OutputStream out = new FileOutputStream(new File(folder(), "file"))) {
                    out.write(said.get(0).getBytes(StandardCharsets.UTF_8));
                } catch (java.io.IOException e) {
                    // Nothing was heard, then.
                }
            }
            finished();
            return;
        }
        final Uri from = result == RESULT_OK && data != null ? data.getData() : null;
        new Thread(() -> {
            if (from != null) copy(from);
            finished();
        }).start();
    }

    private File folder() {
        File f = new File(getFilesDir(), "picked");
        f.mkdirs();
        return f;
    }

    private void copy(Uri from) {
        File to = new File(folder(), "file");
        try (InputStream in = getContentResolver().openInputStream(from); OutputStream out = new FileOutputStream(to)) {
            byte[] part = new byte[1 << 16];
            long all = 0;
            for (int n; (n = in.read(part)) > 0 && all <= MOST; all += n) out.write(part, 0, n);
        } catch (Exception e) {
            to.delete();
        }
    }

    private void mark(String name) {
        try {
            new File(folder(), name).createNewFile();
        } catch (java.io.IOException e) {
            // The app stops looking when another file is asked for.
        }
    }

    private void finished() {
        mark("done");
        runOnUiThread(this::finish);
    }
}
