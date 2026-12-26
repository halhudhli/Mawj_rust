package com.mawj.rust;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import org.json.JSONObject;

/** A touch on «المشهد»: says which work it was, in the app's folder, and opens the app. */
public final class Jump extends Activity {
    @Override
    protected void onCreate(Bundle before) {
        super.onCreate(before);
        Intent why = getIntent();
        try {
            String id = why.getStringExtra("id");
            if (id != null && !id.isEmpty()) {
                byte[] text = new JSONObject().put("id", id).put("kind", why.getStringExtra("kind")).put("name", why.getStringExtra("name")).toString().getBytes(StandardCharsets.UTF_8);
                Files.write(new File(getFilesDir(), "jump.json").toPath(), text);
            }
        } catch (Exception e) {
            // The app opens as usual.
        }
        Intent open = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (open != null) startActivity(open);
        finish();
    }
}
