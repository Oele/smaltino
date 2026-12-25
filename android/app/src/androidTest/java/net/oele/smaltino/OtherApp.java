package net.oele.smaltino;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Parcel;
import android.os.Parcelable;
import android.os.StrictMode;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;

/**
 * Another app, in a window (task) of its own, that shares words to smaltino the way Android's
 * share sheet starts what is chosen there: in the window of the app that shares, without
 * a new task. It lives in the test package, so it is another app to Android, and runs in
 * a process of its own, where the test package has no Kotlin: hence Java.
 */
public class OtherApp extends Activity {
    /** The package to share to. */
    public static final String PACKAGE = "net.oele.smaltino.test.package";
    /** The activity to share to, by its class name. */
    public static final String ACTIVITY = "net.oele.smaltino.test.activity";
    /** The name of a file of its own to share (OtherFiles), instead of words. */
    public static final String FILE = "net.oele.smaltino.test.file";
    /** A list of names to share together, in this order. */
    public static final String FILES = "net.oele.smaltino.test.files";
    /** Put the addresses in ClipData alone, without EXTRA_STREAM. */
    public static final String CLIP_ONLY = "net.oele.smaltino.test.clipOnly";
    /**
     * An address to share as it is, instead: one of smaltino's own files, say, by a `file:`
     * address (which Android's StrictMode stops an app from handing on, unless it is let).
     */
    public static final String STREAM = "net.oele.smaltino.test.stream";
    /**
     * Instead of sharing: a room, to start ACTIVITY with as smaltino's notification of a ring
     * does with "Answer" (with its extras, by their names), for the account in ACCOUNT.
     */
    public static final String ANSWER_IN = "net.oele.smaltino.test.answer";
    /** The account for ANSWER_IN. */
    public static final String ACCOUNT = "net.oele.smaltino.test.account";
    /**
     * Instead: a share whose file is a Parcelable of a class that only the sharing app has,
     * as an app may send by mistake or on purpose. smaltino cannot unpack it.
     */
    public static final String STRANGER = "net.oele.smaltino.test.stranger";

    /** What STRANGER shares. On the way out its class is given a name that no app here has. */
    public static class Stranger implements Parcelable {
        public static final Creator<Stranger> CREATOR = new Creator<Stranger>() {
            @Override
            public Stranger createFromParcel(Parcel in) {
                in.readString();
                return new Stranger();
            }

            @Override
            public Stranger[] newArray(int size) {
                return new Stranger[size];
            }
        };

        @Override
        public int describeContents() {
            return 0;
        }

        @Override
        public void writeToParcel(Parcel out, int flags) {
            out.writeString("only the sharing app knows what this is");
        }
    }

    /**
     * `extras` as they are sent, with Stranger's class called by a name of no class anywhere
     * (of the same length): while it is tested, the test package's classes are on the tested
     * app's own class path, where Stranger itself would be found.
     */
    private static Bundle unknownToAnyone(Bundle extras) {
        Parcel out = Parcel.obtain();
        extras.writeToParcel(out, 0);
        byte[] bytes = out.marshall();
        out.recycle();
        String name = Stranger.class.getName();
        byte[] from = name.getBytes(StandardCharsets.UTF_16LE);
        byte[] to = (name.substring(0, name.length() - 1) + "x").getBytes(StandardCharsets.UTF_16LE);
        for (int at = 0; at + from.length <= bytes.length; at++) {
            boolean same = true;
            for (int i = 0; i < from.length && same; i++) same = bytes[at + i] == from[i];
            if (same) System.arraycopy(to, 0, bytes, at, to.length);
        }
        Parcel in = Parcel.obtain();
        in.unmarshall(bytes, 0, bytes.length);
        in.setDataPosition(0);
        Bundle read = in.readBundle(OtherApp.class.getClassLoader());
        in.recycle();
        return read;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        // It shares once. Made again (its window stays behind, and a later test that turns or
        // resizes the screen has it made anew), it does not share a second time.
        if (savedInstanceState != null) return;
        Intent asked = getIntent();
        String words = asked.getStringExtra(Intent.EXTRA_TEXT);
        String file = asked.getStringExtra(FILE);
        String stream = asked.getStringExtra(STREAM);
        String room = asked.getStringExtra(ANSWER_IN);
        String to = asked.getStringExtra(PACKAGE);
        String activity = asked.getStringExtra(ACTIVITY);
        if (to == null || activity == null) return;
        if (asked.getBooleanExtra(STRANGER, false)) {
            Bundle extras = new Bundle();
            extras.putString(Intent.EXTRA_TEXT, "words beside it");
            extras.putParcelable(Intent.EXTRA_STREAM, new Stranger());
            // Packed as it is (replaceExtras keeps it so; putExtras unpacks it): Android
            // reads EXTRA_STREAM of a share that is not, on its way out, and stopped here.
            startActivity(new Intent(Intent.ACTION_SEND).setClassName(to, activity).setType("text/plain")
                    .replaceExtras(unknownToAnyone(extras)));
            return;
        }
        if (room != null) {
            startActivity(new Intent().setClassName(to, activity)
                    .putExtra("net.oele.smaltino.room", room)
                    .putExtra("net.oele.smaltino.account", asked.getStringExtra(ACCOUNT))
                    .putExtra("net.oele.smaltino.answer", true));
            return;
        }
        if (stream != null) {
            StrictMode.setVmPolicy(new StrictMode.VmPolicy.Builder().build());
            startActivity(new Intent(Intent.ACTION_SEND).setClassName(to, activity).setType("text/plain")
                    .putExtra(Intent.EXTRA_STREAM, Uri.parse(stream)));
            return;
        }
        String shortcut = asked.getStringExtra(Intent.EXTRA_SHORTCUT_ID);
        String[] files = asked.getStringArrayExtra(FILES);
        if (files != null && files.length > 0) {
            // Choose the package, letting Android find the activity through its intent filter.
            Intent share = new Intent(Intent.ACTION_SEND_MULTIPLE).setPackage(to).setType("text/plain");
            ArrayList<Uri> streams = new ArrayList<>();
            for (String name : files) streams.add(Uri.parse("content://" + OtherFiles.AUTHORITY + "/" + name));
            ClipData clip = ClipData.newRawUri("files", streams.get(0));
            for (int i = 1; i < streams.size(); i++) clip.addItem(new ClipData.Item(streams.get(i)));
            share.setClipData(clip);
            if (!asked.getBooleanExtra(CLIP_ONLY, false)) share.putParcelableArrayListExtra(Intent.EXTRA_STREAM, streams);
            if (words != null) share.putExtra(Intent.EXTRA_TEXT, words);
            if (shortcut != null) share.putExtra(Intent.EXTRA_SHORTCUT_ID, shortcut);
            startActivity(share.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
            return;
        }
        if (words == null && file == null) return;
        Intent share = new Intent(Intent.ACTION_SEND).setClassName(to, activity).setType("text/plain");
        if (words != null) share.putExtra(Intent.EXTRA_TEXT, words);
        if (shortcut != null) share.putExtra(Intent.EXTRA_SHORTCUT_ID, shortcut);
        if (file != null) {
            // As an app shares one of its files: readable by whoever receives it, and no one else.
            share.putExtra(Intent.EXTRA_STREAM, Uri.parse("content://" + OtherFiles.AUTHORITY + "/" + file));
            share.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        }
        startActivity(share);
    }
}
