package com.gauravssnl.rserver;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Build;
import android.os.Bundle;
import android.os.IBinder;
import android.view.View;
import android.widget.Button;
import android.widget.TextView;
import android.widget.Toast;

import java.util.List;

public class MainActivity extends Activity implements LogStore.Listener {

    private TextView statusView;
    private TextView logsView;
    private volatile boolean bound;
    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            bound = true;
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            bound = false;
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        statusView = (TextView) findViewById(R.id.status);
        logsView = (TextView) findViewById(R.id.logs);
        // textIsSelectable installs a movement method that supports text selection;
        // do not overwrite it with ScrollingMovementMethod or long-press copy stops working.
        logsView.setTextIsSelectable(true);

        Button start = (Button) findViewById(R.id.start);
        Button stop = (Button) findViewById(R.id.stop);
        Button copy = (Button) findViewById(R.id.copy);
        Button clear = (Button) findViewById(R.id.clear);

        start.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                startProxyService();
            }
        });
        stop.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                stopProxyService();
            }
        });
        copy.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                copyLogs();
            }
        });
        clear.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                LogStore.get().clear();
            }
        });
    }

    private void startProxyService() {
        Intent intent = new Intent(this, RServerService.class);
        intent.setAction(RServerService.ACTION_START);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(intent);
        } else {
            startService(intent);
        }
        bindService(new Intent(this, RServerService.class), connection, Context.BIND_AUTO_CREATE);
        LogStore.get().add("[ui] start requested");
    }

    private void stopProxyService() {
        Intent intent = new Intent(this, RServerService.class);
        intent.setAction(RServerService.ACTION_STOP);
        startService(intent);
        LogStore.get().add("[ui] stop requested");
    }

    private void copyLogs() {
        String text = logsView.getText().toString();
        ClipboardManager clipboard =
                (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (clipboard != null) {
            clipboard.setPrimaryClip(ClipData.newPlainText("rserver logs", text));
            Toast.makeText(this, "Logs copied", Toast.LENGTH_SHORT).show();
        }
    }

    @Override
    protected void onStart() {
        super.onStart();
        LogStore.get().addListener(this);
        bindService(new Intent(this, RServerService.class), connection, Context.BIND_AUTO_CREATE);
    }

    @Override
    protected void onStop() {
        LogStore.get().removeListener(this);
        if (bound) {
            unbindService(connection);
            bound = false;
        }
        super.onStop();
    }

    @Override
    public void onLogsChanged(final List<String> logs) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                statusView.setText(LogStore.get().isRunning()
                        ? "Status: running (0.0.0.0:8080)" : "Status: stopped");
                StringBuilder sb = new StringBuilder();
                for (String line : logs) {
                    sb.append(line).append('\n');
                }
                logsView.setText(sb.toString());
            }
        });
    }
}
