package com.mawj.rust;

import android.Manifest;
import android.app.Activity;
import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.os.Build;
import java.time.LocalDate;
import java.time.ZoneId;
import java.util.Map;

/**
 * Tells of a release or an episode on its day. The system wakes only a Java class for that, whether
 * the app is open or not. What is to be told is kept here too, because a restart forgets alarms.
 */
public final class Reminder extends BroadcastReceiver {
    private static final String KEPT = "reminders", CHANNEL = "releases";
    private static final int HOUR = 18;

    /** False when the day cannot be read or the system takes no alarm. */
    public static boolean set(Activity from, int id, String day, String text) {
        if (Build.VERSION.SDK_INT >= 33 && from.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            from.runOnUiThread(() -> from.requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 1));
        }
        kept(from).edit().putString(Integer.toString(id), day + "|" + text).apply();
        return wake(from, id, day, text);
    }

    public static void drop(Context from, int id) {
        kept(from).edit().remove(Integer.toString(id)).apply();
        from.getSystemService(AlarmManager.class).cancel(call(from, id, ""));
    }

    private static SharedPreferences kept(Context from) {
        return from.getSharedPreferences(KEPT, Context.MODE_PRIVATE);
    }

    private static boolean wake(Context from, int id, String day, String text) {
        try {
            // «2026-12-22T20» names its hour too.
            int hour = day.length() > 11 ? Integer.parseInt(day.substring(11)) : HOUR;
            long at = LocalDate.parse(day.substring(0, 10)).atTime(hour, 0).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli();
            from.getSystemService(AlarmManager.class).setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, call(from, id, text));
            return true;
        } catch (RuntimeException e) {
            return false;
        }
    }

    private static PendingIntent call(Context from, int id, String text) {
        Intent to = new Intent(from, Reminder.class).putExtra("id", id).putExtra("text", text);
        return PendingIntent.getBroadcast(from, id, to, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    @Override
    public void onReceive(Context here, Intent why) {
        if (Intent.ACTION_BOOT_COMPLETED.equals(why.getAction())) {
            for (Map.Entry<String, ?> e : kept(here).getAll().entrySet()) {
                String[] parts = String.valueOf(e.getValue()).split("\\|", 2);
                if (parts.length == 2) wake(here, Integer.parseInt(e.getKey()), parts[0], parts[1]);
            }
            return;
        }
        int id = why.getIntExtra("id", 0);
        String text = why.getStringExtra("text");
        kept(here).edit().remove(Integer.toString(id)).apply();
        if (text == null || text.isEmpty()) return;
        NotificationManager board = here.getSystemService(NotificationManager.class);
        board.createNotificationChannel(new NotificationChannel(CHANNEL, "مواعيد العرض", NotificationManager.IMPORTANCE_DEFAULT));
        Intent open = here.getPackageManager().getLaunchIntentForPackage(here.getPackageName());
        board.notify(id, new Notification.Builder(here, CHANNEL)
            .setSmallIcon(R.drawable.wave)
            .setContentTitle("موج")
            .setContentText(text)
            .setStyle(new Notification.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .setContentIntent(PendingIntent.getActivity(here, 0, open, PendingIntent.FLAG_IMMUTABLE))
            .build());
    }
}
