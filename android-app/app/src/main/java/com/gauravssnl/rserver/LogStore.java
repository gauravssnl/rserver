package com.gauravssnl.rserver;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class LogStore {
    public interface Listener {
        void onLogsChanged(List<String> logs);
    }

    private static final int MAX_LINES = 2000;
    private static final LogStore INSTANCE = new LogStore();

    private final List<String> logs = new ArrayList<String>();
    private final List<Listener> listeners = new ArrayList<Listener>();
    private boolean running = false;

    private LogStore() {}

    public static LogStore get() {
        return INSTANCE;
    }

    public synchronized void add(String line) {
        logs.add(line);
        while (logs.size() > MAX_LINES) {
            logs.remove(0);
        }
        notifyListeners();
    }

    public synchronized void clear() {
        logs.clear();
        notifyListeners();
    }

    public synchronized List<String> snapshot() {
        return Collections.unmodifiableList(new ArrayList<String>(logs));
    }

    public synchronized void addListener(Listener listener) {
        if (!listeners.contains(listener)) {
            listeners.add(listener);
        }
        listener.onLogsChanged(snapshot());
    }

    public synchronized void removeListener(Listener listener) {
        listeners.remove(listener);
    }

    public synchronized void setRunning(boolean running) {
        this.running = running;
        notifyListeners();
    }

    public synchronized boolean isRunning() {
        return running;
    }

    private void notifyListeners() {
        List<String> copy = snapshot();
        for (Listener listener : new ArrayList<Listener>(listeners)) {
            try {
                listener.onLogsChanged(copy);
            } catch (Throwable ignored) {
                // Don't let one bad listener break logging for others.
            }
        }
    }
}
