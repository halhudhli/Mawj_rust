package com.mawj.rust;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.os.Bundle;
import android.text.TextPaint;
import android.text.TextUtils;
import android.widget.RemoteViews;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import org.json.JSONObject;

/**
 * «المشهد»: the last work left half-way, on the tablet's own home screen. The system shows such a thing
 * only through a Java class. What it says and its picture are written by the app in its folder.
 */
public final class Scene extends AppWidgetProvider {
    private static final int GOLD = 0xFFD6B36A, LIGHT = 0xFFF1DDA6, GROUND = 0xFF070D14, WORDS = 0xFFF6F1E4, SOFT = 0xFFC3CCD6;

    /** Told by the app when there is something new to show. */
    public static int renew(Context here) {
        AppWidgetManager board = AppWidgetManager.getInstance(here);
        if (board == null) return 0;
        int[] all = board.getAppWidgetIds(new ComponentName(here, Scene.class));
        for (int id : all) show(here, board, id);
        return all.length;
    }

    @Override
    public void onUpdate(Context here, AppWidgetManager board, int[] all) {
        for (int id : all) show(here, board, id);
    }

    @Override
    public void onAppWidgetOptionsChanged(Context here, AppWidgetManager board, int id, Bundle how) {
        show(here, board, id);
    }

    private static void show(Context here, AppWidgetManager board, int id) {
        JSONObject of = new JSONObject();
        try {
            of = new JSONObject(new String(Files.readAllBytes(new File(here.getFilesDir(), "scene.json").toPath()), StandardCharsets.UTF_8));
        } catch (Exception e) {
            // Nothing is left half-way.
        }
        Bundle how = board.getAppWidgetOptions(id);
        boolean tall = here.getResources().getConfiguration().orientation == android.content.res.Configuration.ORIENTATION_PORTRAIT;
        float dot = here.getResources().getDisplayMetrics().density;
        int w = how.getInt(tall ? AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH : AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, 360), h = how.getInt(tall ? AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT : AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 180);
        if (w < 60) w = 360;
        if (h < 60) h = 180;
        // The system takes no larger a picture than its screen.
        float scale = Math.min(dot, 1100f / Math.max(w, h));
        RemoteViews view = new RemoteViews(here.getPackageName(), R.layout.scene);
        view.setImageViewBitmap(R.id.scene, draw(here, of, w, h, scale));
        String name = of.optString("name");
        view.setContentDescription(R.id.scene, name.isEmpty() ? "موج" : "متابعة المشاهدة: " + name);
        Intent to = new Intent(here, Jump.class).putExtra("id", of.optString("id")).putExtra("kind", of.optString("kind")).putExtra("name", name).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        view.setOnClickPendingIntent(R.id.scene, PendingIntent.getActivity(here, 7, to, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        board.updateAppWidget(id, view);
    }

    private static Bitmap draw(Context here, JSONObject of, int w, int h, float scale) {
        Bitmap out = Bitmap.createBitmap(Math.round(w * scale), Math.round(h * scale), Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(out);
        c.scale(scale, scale);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        RectF all = new RectF(0, 0, w, h);
        p.setColor(GROUND);
        c.drawRoundRect(all, 26, 26, p);
        p.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.SRC_ATOP));
        Bitmap picture = null;
        try {
            BitmapFactory.Options size = new BitmapFactory.Options();
            String file = new File(here.getFilesDir(), "scene.img").getPath();
            size.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(file, size);
            int less = 1;
            while (size.outWidth / (less * 2) >= w * scale && size.outHeight / (less * 2) >= h * scale) less *= 2;
            size = new BitmapFactory.Options();
            size.inSampleSize = less;
            picture = of.has("name") ? BitmapFactory.decodeFile(file, size) : null;
        } catch (RuntimeException | OutOfMemoryError e) {
            // The words alone, then.
        }
        if (picture != null) {
            float k = Math.max((float) w / picture.getWidth(), (float) h / picture.getHeight());
            float pw = picture.getWidth() * k, ph = picture.getHeight() * k;
            c.drawBitmap(picture, null, new RectF((w - pw) / 2, (h - ph) * .35f, (w + pw) / 2, (h - ph) * .35f + ph), p);
        } else {
            p.setShader(new LinearGradient(0, 0, w, h, 0xFF1B2A38, 0xFF0D1620, Shader.TileMode.CLAMP));
            c.drawRect(all, p);
        }
        p.setShader(new LinearGradient(0, h, 0, 0, new int[] {0xEB070D14, 0x80070D14, 0x00070D14}, new float[] {0, .40f, .85f}, Shader.TileMode.CLAMP));
        c.drawRect(all, p);
        p.setShader(new LinearGradient(w, 0, w * .25f, 0, 0x59070D14, 0x00070D14, Shader.TileMode.CLAMP));
        c.drawRect(all, p);
        p.setShader(null);
        p.setXfermode(null);

        float edge = Math.max(16, Math.min(26, h * .12f)), line = h - edge;
        boolean some = of.has("name");
        // How far the watching has come: the golden wave, from the right.
        wave(c, p, edge, w - edge, line, 1, 0x47EEF2F6);
        float part = (float) of.optDouble("part", 0);
        if (part > 0) wave(c, p, edge, w - edge, line, Math.min(1, part), GOLD);

        float play = Math.max(38, Math.min(56, h * .28f)), room = w - 2 * edge;
        if (some && w > 200) {
            float x = edge + play / 2, y = line - 16 - play / 2;
            p.setStyle(Paint.Style.FILL);
            p.setColor(GOLD);
            c.drawCircle(x, y, play / 2, p);
            Path t = new Path();
            float s = play * .19f;
            t.moveTo(x - s * .75f, y - s);
            t.lineTo(x + s * 1.05f, y);
            t.lineTo(x - s * .75f, y + s);
            t.close();
            p.setColor(GROUND);
            c.drawPath(t, p);
            room -= play + 14;
        }
        TextPaint words = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        words.setTextAlign(Paint.Align.RIGHT);
        Typeface plain = face(here, "PlexArabic-SemiBold.ttf"), high = face(here, "Amiri-Bold.ttf");
        String under = some ? of.optString("under") : "ما يُشاهَد في موج يظهر هنا";
        float y = line - 20;
        if (!under.isEmpty()) {
            words.setTypeface(plain);
            words.setTextSize(13);
            words.setColor(some ? LIGHT : SOFT);
            c.drawText(cut(under, words, room), w - edge, y, words);
            y -= 25;
        }
        words.setTypeface(high);
        words.setTextSize(Math.max(20, Math.min(34, h * .17f)));
        words.setColor(WORDS);
        c.drawText(cut(some ? of.optString("name") : "موج", words, room), w - edge, y, words);
        if (some && h > 150) {
            words.setTypeface(plain);
            words.setTextSize(12);
            words.setColor(SOFT);
            c.drawText(cut("متابعة المشاهدة", words, w - 2 * edge), w - edge, edge + 10, words);
        }
        return out;
    }

    private static String cut(String text, TextPaint words, float room) {
        return TextUtils.ellipsize(text, words, room, TextUtils.TruncateAt.END).toString();
    }

    private static Typeface face(Context here, String name) {
        try {
            return Typeface.createFromAsset(here.getAssets(), "faces/" + name);
        } catch (RuntimeException e) {
            return Typeface.DEFAULT_BOLD;
        }
    }

    private static void wave(Canvas c, Paint p, float left, float right, float y, float part, int color) {
        Path path = new Path();
        float end = right - (right - left) * part;
        for (float x = right; x >= end; x -= 1.5f) {
            float at = y + (float) Math.sin((right - x) / 13) * 2.8f;
            if (x == right) path.moveTo(x, at); else path.lineTo(x, at);
        }
        p.setStyle(Paint.Style.STROKE);
        p.setStrokeWidth(3);
        p.setStrokeCap(Paint.Cap.ROUND);
        p.setStrokeJoin(Paint.Join.ROUND);
        p.setColor(color);
        c.drawPath(path, p);
        p.setStyle(Paint.Style.FILL);
    }
}
