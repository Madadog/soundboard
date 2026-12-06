package io.github.madadog.fmkeys;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.View;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * The app's activity: a NativeActivity running libfmkeys.so (built from crates/android), plus
 * what only Java can do: full screen without the system bars, and the system's document pickers
 * for saving and opening MIDI files. A picker's outcome goes back to the native side through
 * {@link #fileResult}, which src/android.rs registers when the app starts.
 */
public class MainActivity extends NativeActivity {
    private static final int SAVE = 1;
    private static final int OPEN = 2;
    private static final int MAX_OPEN = 16 << 20;
    /** The bytes waiting for the "save as" picker's answer. */
    private byte[] pending;

    private native void fileResult(boolean save, String name, byte[] data, String error);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        hideBars();
    }

    @Override
    public void onWindowFocusChanged(boolean focus) {
        super.onWindowFocusChanged(focus);
        if (focus) hideBars();
    }

    /** Full screen; a swipe from an edge shows the bars for a moment. */
    @SuppressWarnings("deprecation")
    private void hideBars() {
        getWindow().getDecorView().setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }

    /** Called from the native thread: ask where to save {@code data}. */
    public void saveFile(final String name, final String mime, final byte[] data) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                pending = data;
                Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType(mime);
                i.putExtra(Intent.EXTRA_TITLE, name);
                try {
                    startActivityForResult(i, SAVE);
                } catch (Exception e) {
                    pending = null;
                    report(true, null, null, "No app here can save files.");
                }
            }
        });
    }

    /** Called from the native thread: pick a file to open. */
    public void openFile(final String mime) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("*/*");
                // File managers label MIDI files in several ways, or not at all.
                i.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                        mime, "audio/mid", "audio/x-midi", "audio/x-mid", "audio/sp-midi",
                        "application/x-midi", "application/octet-stream"});
                try {
                    startActivityForResult(i, OPEN);
                } catch (Exception e) {
                    report(false, null, null, "No app here can open files.");
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent intent) {
        super.onActivityResult(request, result, intent);
        if (request != SAVE && request != OPEN) return;
        boolean save = request == SAVE;
        byte[] out = pending;
        pending = null;
        Uri uri = intent == null ? null : intent.getData();
        if (result != RESULT_OK || uri == null) {
            report(save, null, null, null);
            return;
        }
        String name = displayName(uri);
        try {
            if (save) {
                if (out == null) throw new IOException("nothing to save");
                OutputStream os;
                try {
                    os = getContentResolver().openOutputStream(uri, "wt");
                } catch (Exception e) {
                    os = getContentResolver().openOutputStream(uri, "w");
                }
                if (os == null) throw new IOException("the file could not be written");
                try {
                    os.write(out);
                } finally {
                    os.close();
                }
                report(true, name, null, null);
            } else {
                InputStream is = getContentResolver().openInputStream(uri);
                if (is == null) throw new IOException("the file could not be read");
                ByteArrayOutputStream buf = new ByteArrayOutputStream();
                try {
                    byte[] chunk = new byte[8192];
                    int n;
                    while ((n = is.read(chunk)) > 0) {
                        buf.write(chunk, 0, n);
                        if (buf.size() > MAX_OPEN) throw new IOException("the file is too large");
                    }
                } finally {
                    is.close();
                }
                report(false, name, buf.toByteArray(), null);
            }
        } catch (Exception e) {
            report(save, null, null, (save ? "Could not save " : "Could not open ") + name + ": " + e.getMessage());
        }
    }

    private String displayName(Uri uri) {
        Cursor c = null;
        try {
            c = getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null);
            if (c != null && c.moveToFirst() && !c.isNull(0)) return c.getString(0);
        } catch (Exception e) {
            // fall through to the path
        } finally {
            if (c != null) c.close();
        }
        String last = uri.getLastPathSegment();
        return last != null ? last : "file";
    }

    private void report(boolean save, String name, byte[] data, String error) {
        try {
            fileResult(save, name, data, error);
        } catch (UnsatisfiedLinkError e) {
            // The native side did not start; nothing is waiting for this.
        }
    }
}
