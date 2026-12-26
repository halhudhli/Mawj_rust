package com.mawj.rust;

import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.os.Build;
import android.os.CancellationSignal;

/** Asks for a finger. The system tells the answer only to a class that extends one of its own. */
public final class Finger {
    /** 0 nothing yet, 1 yes, 2 no. */
    private static volatile int answer;

    public static boolean ready(Activity here) {
        if (Build.VERSION.SDK_INT < 29) return Build.VERSION.SDK_INT == 28 && here.getPackageManager().hasSystemFeature(PackageManager.FEATURE_FINGERPRINT);
        BiometricManager m = (BiometricManager) here.getSystemService(Context.BIOMETRIC_SERVICE);
        return m != null && m.canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS;
    }

    public static boolean ask(Activity here, String title) {
        if (!ready(here)) return false;
        answer = 0;
        here.runOnUiThread(() -> {
            try {
                new BiometricPrompt.Builder(here).setTitle(title).setNegativeButton("الرمز", here.getMainExecutor(), (d, w) -> answer = 2).build()
                    .authenticate(new CancellationSignal(), here.getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
                        @Override public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult r) { answer = 1; }
                        @Override public void onAuthenticationError(int code, CharSequence why) { if (answer != 1) answer = 2; }
                    });
            } catch (RuntimeException e) {
                answer = 2;
            }
        });
        return true;
    }

    public static int said() {
        return answer;
    }
}
