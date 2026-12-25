package net.oele.smaltino;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/**
 * The files of the other app (OtherApp), which it lets smaltino read only by sharing them:
 * not exported, readable through a permission granted with the share. Any name is a small
 * text file that says its own name.
 */
public class OtherFiles extends ContentProvider {
    public static final String AUTHORITY = "net.oele.smaltino.test.files";

    private static String says(Uri uri) {
        return "the file " + uri.getLastPathSegment() + " of the other app\n";
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public String getType(Uri uri) {
        return "text/plain";
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        MatrixCursor row = new MatrixCursor(new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
        row.addRow(new Object[] {uri.getLastPathSegment(), says(uri).getBytes(StandardCharsets.UTF_8).length});
        return row;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        File file = new File(getContext().getCacheDir(), "shared-" + uri.getLastPathSegment());
        // A cloud file not available until the second attempt. Each test gives it a new name.
        boolean unavailable = file.getName().startsWith("shared-retry-") && !file.exists();
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(says(uri).getBytes(StandardCharsets.UTF_8));
        } catch (IOException e) {
            throw new FileNotFoundException(e.getMessage());
        }
        if (unavailable) throw new FileNotFoundException("not yet available");
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }
}
