package com.mawj.rust;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * The system hands a picked file only to a Java class, so this one asks for it, copies it into the
 * app's folder and leaves. Everything else is Rust. It writes «file» first and «done» last.
 */
public final class PickActivity extends Activity {
    private static final long MOST = 32L << 20;

    @Override
    protected void onCreate(Bundle before) {
        super.onCreate(before);
        if (before != null) return;
        try {
            startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), 1);
        } catch (RuntimeException e) {
            finished();
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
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

    private void finished() {
        try {
            new File(folder(), "done").createNewFile();
        } catch (java.io.IOException e) {
            // The app stops looking when another file is asked for.
        }
        runOnUiThread(this::finish);
    }
}
