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
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;

import java.util.List;

public class MainActivity extends Activity implements LogStore.Listener {

    private TextView statusPill;
    private TextView statusDetail;
    private TextView logsView;
    private ScrollView logScroll;
    private EditText hostInput;
    private EditText portInput;
    private Button startStopButton;
    private Button tabLogs;
    private Button tabSettings;
    private View logsGroup;
    private View settingsGroup;
    private Switch decipherSwitch;
    private volatile boolean bound;
    private boolean autoScroll = true;
    private String lastRenderedLogs = "";
    private static final String PREFS = "rserver_prefs";
    private static final String KEY_DECIPHER_HTTPS = "decipher_https";
    private static final String KEY_SELECTED_TAB = "selected_tab";
    private static final String TAB_LOGS = "logs";
    private static final String TAB_SETTINGS = "settings";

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

        statusPill = (TextView) findViewById(R.id.status_pill);
        statusDetail = (TextView) findViewById(R.id.status_detail);
        logsView = (TextView) findViewById(R.id.logs);
        logScroll = (ScrollView) findViewById(R.id.log_scroll);
        hostInput = (EditText) findViewById(R.id.host_input);
        portInput = (EditText) findViewById(R.id.port_input);
        startStopButton = (Button) findViewById(R.id.start_stop);
        tabLogs = (Button) findViewById(R.id.tab_logs);
        tabSettings = (Button) findViewById(R.id.tab_settings);
        logsGroup = (View) findViewById(R.id.logs_group);
        settingsGroup = (View) findViewById(R.id.settings_group);
        decipherSwitch = (Switch) findViewById(R.id.decipher_switch);

        String savedTab = getSharedPreferences(PREFS, MODE_PRIVATE)
                .getString(KEY_SELECTED_TAB, TAB_LOGS);
        selectTab(TAB_SETTINGS.equals(savedTab));
        Button copy = (Button) findViewById(R.id.copy);
        Button share = (Button) findViewById(R.id.share);
        Button clear = (Button) findViewById(R.id.clear);

        boolean decipher = getSharedPreferences(PREFS, MODE_PRIVATE).getBoolean(KEY_DECIPHER_HTTPS, true);
        decipherSwitch.setChecked(decipher);
        decipherSwitch.setOnCheckedChangeListener(new CompoundButton.OnCheckedChangeListener() {
            @Override
            public void onCheckedChanged(CompoundButton buttonView, boolean isChecked) {
                getSharedPreferences(PREFS, MODE_PRIVATE).edit().putBoolean(KEY_DECIPHER_HTTPS, isChecked).apply();
                LogStore.get().add("[ui] decipher HTTPS " + (isChecked ? "enabled" : "disabled")
                        + " (applies on next start)");
            }
        });

        logsView.setTextIsSelectable(true);
        logsView.setOnLongClickListener(new View.OnLongClickListener() {
            @Override
            public boolean onLongClick(View v) {
                // Let the system text selection handle long-press; don't consume it.
                return false;
            }
        });

        startStopButton.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                if (LogStore.get().isRunning()) {
                    stopProxyService();
                } else {
                    startProxyService();
                }
            }
        });

        copy.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                copyLogs();
            }
        });

        share.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                shareLogs();
            }
        });

        clear.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                LogStore.get().clear();
                autoScroll = true;
            }
        });

        tabLogs.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                selectTab(true);
            }
        });

        tabSettings.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                selectTab(false);
            }
        });

        renderLogs(LogStore.get().snapshot());
        renderStatus(LogStore.get().isRunning());
    }

    private void selectTab(boolean logs) {
        tabLogs.setSelected(logs);
        tabSettings.setSelected(!logs);
        logsGroup.setVisibility(logs ? View.VISIBLE : View.GONE);
        settingsGroup.setVisibility(logs ? View.GONE : View.VISIBLE);
        getSharedPreferences(PREFS, MODE_PRIVATE).edit()
                .putString(KEY_SELECTED_TAB, logs ? TAB_LOGS : TAB_SETTINGS).apply();
        if (logs) {
            autoScroll = true;
            scrollLogsToBottom();
        }
    }

    private void startProxyService() {
        if (Build.VERSION.SDK_INT >= 33) {
            if (checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                    != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS}, 1001);
            }
        }
        boolean decipher = decipherSwitch != null && decipherSwitch.isChecked();
        String host = hostInput != null ? hostInput.getText().toString().trim() : "";
        if (host.isEmpty()) {
            host = "0.0.0.0";
        }
        int port = 8080;
        if (portInput != null) {
            try {
                port = Integer.parseInt(portInput.getText().toString().trim());
            } catch (NumberFormatException ignored) {
            }
        }
        Intent intent = new Intent(this, RServerService.class);
        intent.setAction(RServerService.ACTION_START);
        intent.putExtra(RServerService.EXTRA_HOST, host);
        intent.putExtra(RServerService.EXTRA_PORT, port);
        intent.putExtra(RServerService.EXTRA_DECIPHER_HTTPS, decipher);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(intent);
        } else {
            startService(intent);
        }
        bindService(new Intent(this, RServerService.class), connection, Context.BIND_AUTO_CREATE);
        LogStore.get().add("[ui] start requested (decipher HTTPS=" + decipher + ")");
        autoScroll = true;
    }

    private void stopProxyService() {
        Intent intent = new Intent(this, RServerService.class);
        intent.setAction(RServerService.ACTION_STOP);
        startService(intent);
        LogStore.get().add("[ui] stop requested");
    }

    private void copyLogs() {
        String text = currentLogText();
        if (text.trim().isEmpty()) {
            Toast.makeText(this, R.string.logs_empty_toast, Toast.LENGTH_SHORT).show();
            return;
        }
        ClipboardManager clipboard =
                (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (clipboard != null) {
            clipboard.setPrimaryClip(ClipData.newPlainText("rserver logs", text));
            Toast.makeText(this, R.string.logs_copied, Toast.LENGTH_SHORT).show();
        }
    }

    private void shareLogs() {
        String text = currentLogText();
        if (text.trim().isEmpty()) {
            Toast.makeText(this, R.string.logs_empty_toast, Toast.LENGTH_SHORT).show();
            return;
        }
        Intent send = new Intent(Intent.ACTION_SEND);
        send.setType("text/plain");
        send.putExtra(Intent.EXTRA_SUBJECT, "rserver logs");
        send.putExtra(Intent.EXTRA_TEXT, text);
        startActivity(Intent.createChooser(send, getString(R.string.share_logs)));
    }

    private String currentLogText() {
        CharSequence text = logsView.getText();
        return text == null ? "" : text.toString();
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
                renderStatus(LogStore.get().isRunning());
                renderLogs(logs);
            }
        });
    }

    private void renderStatus(boolean running) {
        boolean decipher = decipherSwitch != null && decipherSwitch.isChecked();
        String host = "0.0.0.0";
        int port = 8080;
        if (hostInput != null) {
            String h = hostInput.getText().toString().trim();
            if (!h.isEmpty()) {
                host = h;
            }
        }
        if (portInput != null) {
            try {
                port = Integer.parseInt(portInput.getText().toString().trim());
            } catch (NumberFormatException ignored) {
            }
        }
        if (running) {
            statusPill.setText(R.string.status_running);
            statusPill.setBackgroundResource(R.drawable.bg_status_pill_running);
            statusPill.setTextColor(getResources().getColor(R.color.md_status_running_fg));
            statusDetail.setText("Proxy active on " + host + ":" + port
                    + ". Decipher HTTPS: " + (decipher ? "on" : "off") + ".");
            startStopButton.setText(R.string.action_stop);
        } else {
            statusPill.setText(R.string.status_stopped);
            statusPill.setBackgroundResource(R.drawable.bg_status_pill_stopped);
            statusPill.setTextColor(getResources().getColor(R.color.md_status_stopped_fg));
            statusDetail.setText("Tap Start to run rserver. Decipher HTTPS: "
                    + (decipher ? "on" : "off") + ".");
            startStopButton.setText(R.string.action_start);
        }
        decipherSwitch.setEnabled(!running);
        decipherSwitch.setAlpha(running ? 0.5f : 1.0f);
    }

    private void renderLogs(List<String> logs) {
        String text;
        if (logs == null || logs.isEmpty()) {
            text = getString(R.string.logs_empty);
        } else {
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < logs.size(); i++) {
                sb.append(logs.get(i));
                if (i < logs.size() - 1) {
                    sb.append('\n');
                }
            }
            text = sb.toString();
        }

        if (text.equals(lastRenderedLogs)) {
            return;
        }
        lastRenderedLogs = text;

        boolean atBottom = isNearBottom();
        logsView.setText(text);
        if (autoScroll || atBottom) {
            scrollLogsToBottom();
        }
    }

    private void scrollLogsToBottom() {
        logScroll.post(new Runnable() {
            @Override
            public void run() {
                logScroll.fullScroll(View.FOCUS_DOWN);
            }
        });
    }

    private boolean isNearBottom() {
        View child = logScroll.getChildAt(0);
        if (child == null) {
            return true;
        }
        int diff = child.getBottom() - (logScroll.getHeight() + logScroll.getScrollY());
        return diff <= 120;
    }
}
