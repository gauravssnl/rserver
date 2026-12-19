package com.gauravssnl.rserver;

import android.app.Notification;
import android.app.Notification.Action;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.os.Binder;
import android.os.Build;
import android.os.IBinder;

import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;

public class RServerService extends Service {

    public static final String ACTION_START = "com.gauravssnl.rserver.action.START";
    public static final String ACTION_STOP = "com.gauravssnl.rserver.action.STOP";
    public static final String EXTRA_HOST = "host";
    public static final String EXTRA_PORT = "port";
    public static final String EXTRA_DECIPHER_HTTPS = "decipher_https";

    private static final String CHANNEL_ID = "rserver";
    private static final int NOTIFICATION_ID = 1;

    private final IBinder binder = new LocalBinder();
    private Process process;
    private volatile boolean stopping;

    public class LocalBinder extends Binder {
        public RServerService getService() {
            return RServerService.this;
        }
    }

    @Override
    public IBinder onBind(Intent intent) {
        return binder;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            stopProxy();
            stopForeground(true);
            stopSelf();
            return START_NOT_STICKY;
        }

        startForeground(NOTIFICATION_ID, buildNotification("RServer proxy starting..."));
        if (process == null) {
            String host = intent != null && intent.getStringExtra(EXTRA_HOST) != null
                    ? intent.getStringExtra(EXTRA_HOST) : "0.0.0.0";
            int port = intent != null ? intent.getIntExtra(EXTRA_PORT, 8080) : 8080;
            boolean decipherHttps = intent == null || intent.getBooleanExtra(EXTRA_DECIPHER_HTTPS, true);
            startProxy(host, port, decipherHttps);
        }
        return START_STICKY;
    }

    private void startProxy(final String host, final int port, final boolean decipherHttps) {
        try {
            final File binary = ensureBinary();
            final File caCert = new File(getFilesDir(), "rserver-ca.crt");
            final File caKey = new File(getFilesDir(), "rserver-ca.key");

            ProcessBuilder pb = new ProcessBuilder(
                    binary.getAbsolutePath(),
                    "--host", host,
                    "--port", String.valueOf(port),
                    "--decipher-https", decipherHttps ? "true" : "false",
                    "--ca-cert-path", caCert.getAbsolutePath(),
                    "--ca-key-path", caKey.getAbsolutePath()
            );
            pb.directory(getFilesDir());
            pb.redirectErrorStream(true);
            pb.environment().put("HOME", getFilesDir().getAbsolutePath());

            stopping = false;
            process = pb.start();
            LogStore.get().setRunning(true);
            LogStore.get().add("[app] started: " + binary.getAbsolutePath()
                    + " --host " + host + " --port " + port
                    + " --decipher-https " + decipherHttps);
            LogStore.get().add("[app] CA cert: " + caCert.getAbsolutePath());
            updateNotification("RServer proxy running on " + host + ":" + port
                    + (decipherHttps ? " (decipher)" : " (tunnel)"));

            final Process runningProcess = process;
            Thread reader = new Thread(new Runnable() {
                @Override
                public void run() {
                    readOutput(runningProcess);
                }
            }, "rserver-log-reader");
            reader.setDaemon(true);
            reader.start();

            Thread waiter = new Thread(new Runnable() {
                @Override
                public void run() {
                    waitForExit(runningProcess);
                }
            }, "rserver-waiter");
            waiter.setDaemon(true);
            waiter.start();
        } catch (Throwable t) {
            LogStore.get().add("[app] failed to start: " + t);
            LogStore.get().setRunning(false);
            updateNotification("RServer failed to start");
        }
    }

    private void readOutput(Process p) {
        BufferedReader reader = null;
        try {
            reader = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8));
            String line;
            while ((line = reader.readLine()) != null) {
                LogStore.get().add(line);
            }
        } catch (IOException e) {
            if (!stopping) {
                LogStore.get().add("[app] log reader error: " + e);
            }
        } finally {
            if (reader != null) {
                try {
                    reader.close();
                } catch (IOException ignored) {
                }
            }
        }
    }

    private void waitForExit(Process p) {
        try {
            int code = p.waitFor();
            LogStore.get().add("[app] process exited with code " + code);
        } catch (InterruptedException e) {
            LogStore.get().add("[app] wait interrupted");
            Thread.currentThread().interrupt();
        } finally {
            LogStore.get().setRunning(false);
            if (!stopping) {
                updateNotification("RServer stopped");
                stopSelf();
            }
        }
    }

    private File ensureBinary() throws IOException {
        // App data directories are mounted noexec on modern Android. Native
        // libraries are extracted to nativeLibraryDir with exec permission, so
        // rserver is packaged as lib/<abi>/librserver.so and run from there.
        String libDir = getApplicationInfo().nativeLibraryDir;
        File out = new File(libDir, "librserver.so");
        if (!out.exists()) {
            throw new IOException("Bundled rserver binary not found at "
                    + out.getAbsolutePath() + " (nativeLibraryDir=" + libDir + ")");
        }
        if (!out.canExecute()) {
            throw new IOException("Bundled rserver binary is not executable: "
                    + out.getAbsolutePath());
        }
        return out;
    }

    private void stopProxy() {
        stopping = true;
        Process p = process;
        process = null;
        if (p != null) {
            p.destroy();
            LogStore.get().add("[app] stop requested");
        }
        LogStore.get().setRunning(false);
    }

    private void updateNotification(String text) {
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        nm.notify(NOTIFICATION_ID, buildNotification(text));
    }

    private Notification buildNotification(String text) {
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationChannel channel = new NotificationChannel(
                    CHANNEL_ID,
                    "RServer",
                    NotificationManager.IMPORTANCE_LOW
            );
            channel.setDescription("RServer proxy status");
            nm.createNotificationChannel(channel);
        }

        Notification.Builder b;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            b = new Notification.Builder(this, CHANNEL_ID);
        } else {
            b = new Notification.Builder(this);
        }
        b.setContentTitle("RServer")
                .setContentText(text)
                .setSmallIcon(android.R.drawable.stat_sys_upload)
                .setOngoing(true);

        // Tapping the notification opens the app's UI.
        Intent openIntent = new Intent(this, MainActivity.class);
        openIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        PendingIntent openPi = PendingIntent.getActivity(this, 0, openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT);
        b.setContentIntent(openPi);

        if (Build.VERSION.SDK_INT >= 26) {
            b.addAction(new Action.Builder(android.R.drawable.ic_menu_view,
                    getString(R.string.notification_open), openPi).build());
            Intent stopIntent = new Intent(this, RServerService.class);
            stopIntent.setAction(ACTION_STOP);
            PendingIntent stopPi = PendingIntent.getService(this, 1, stopIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT);
            b.addAction(new Action.Builder(android.R.drawable.ic_menu_view,
                    getString(R.string.action_stop), stopPi).build());
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        }
        return b.build();
    }

    @Override
    public void onDestroy() {
        stopProxy();
        super.onDestroy();
    }
}
