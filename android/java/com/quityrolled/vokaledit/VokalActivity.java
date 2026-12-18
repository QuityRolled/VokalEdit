package com.quityrolled.vokaledit;

import android.Manifest;
import android.app.Activity;
import android.app.NativeActivity;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.DocumentsContract;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.util.Log;
import android.widget.Toast;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.util.ArrayList;

/**
 * NativeActivity entry point that also owns the Android Storage Access Framework
 * pickers used by the Rust file dialog layer.
 */
public class VokalActivity extends NativeActivity {
    private static final String TAG = "VokalEditSAF";
    private static final int REQUEST_PICKER = 41001;
    private static final int REQUEST_PERMISSION = 41002;

    private static final int KIND_FOLDER = 0;
    private static final int KIND_FILE = 1;
    private static final int KIND_FILES = 2;
    private static final int KIND_SAVE = 3;

    private int pendingKind = KIND_FILE;
    private String pendingTitle = "";
    private String pendingName = "";
    private boolean awaitingPermission = false;

    private static native void nativeOnPickerResult(int kind, String[] paths, String error);

    public void startPicker(int kind, String title, String mime, String fileName) {
        pendingKind = kind;
        pendingTitle = title == null ? "" : title;
        pendingName = fileName == null ? "" : fileName;
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (!hasStoragePermission()) {
                    requestStoragePermission();
                    return;
                }
                launchPicker();
            }
        });
    }

    private boolean hasStoragePermission() {
        if (Build.VERSION.SDK_INT >= 30) {
            return Environment.isExternalStorageManager();
        }
        if (Build.VERSION.SDK_INT >= 29) {
            return checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED;
        }
        return checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
            && checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED;
    }

    private void requestStoragePermission() {
        if (awaitingPermission) {
            return;
        }
        awaitingPermission = true;
        Log.i(TAG, "Requesting storage permission for kind " + pendingKind);
        if (Build.VERSION.SDK_INT >= 30) {
            try {
                Intent intent = new Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:" + getPackageName())
                );
                startActivityForResult(intent, REQUEST_PERMISSION);
            } catch (Exception error) {
                try {
                    startActivityForResult(
                        new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
                        REQUEST_PERMISSION
                    );
                } catch (Exception fallbackError) {
                    awaitingPermission = false;
                    finishWithError(pendingKind, "Cannot open the storage permission screen: " + fallbackError.getMessage());
                }
            }
        } else {
            ArrayList<String> permissions = new ArrayList<>();
            permissions.add(Manifest.permission.READ_EXTERNAL_STORAGE);
            if (Build.VERSION.SDK_INT < 29) {
                permissions.add(Manifest.permission.WRITE_EXTERNAL_STORAGE);
            }
            requestPermissions(permissions.toArray(new String[0]), REQUEST_PERMISSION);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (awaitingPermission) {
            awaitingPermission = false;
            if (hasStoragePermission()) {
                Log.i(TAG, "Storage permission granted");
                launchPicker();
            } else {
                finishWithError(
                    pendingKind,
                    "Storage permission is required to pick folders and files on phone storage."
                );
            }
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        // The permission dialog returns to onResume, which launches or fails the pending picker.
    }

    private void launchPicker() {
        Intent intent;
        switch (pendingKind) {
            case KIND_FOLDER:
                intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                intent.addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION
                        | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                        | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
                );
                break;
            case KIND_FILE:
            case KIND_FILES:
                intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                if (pendingKind == KIND_FILES) {
                    intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                }
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                break;
            default:
                intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                if (!pendingName.isEmpty()) {
                    intent.putExtra(Intent.EXTRA_TITLE, pendingName);
                }
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                break;
        }
        try {
            Log.i(TAG, "Launching picker kind " + pendingKind);
            startActivityForResult(intent, REQUEST_PICKER);
        } catch (Exception error) {
            finishWithError(pendingKind, "No document picker is available: " + error.getMessage());
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQUEST_PICKER) {
            return;
        }
        int kind = pendingKind;
        if (resultCode != Activity.RESULT_OK || data == null) {
            Log.i(TAG, "Picker cancelled kind " + kind);
            deliver(kind, new String[0], "");
            return;
        }
        ArrayList<String> out = new ArrayList<>();
        try {
            if (kind == KIND_FOLDER) {
                Uri uri = data.getData();
                String path = resolveUriToPath(uri, true);
                if (path == null) {
                    throw new IllegalStateException("Choose a folder on this phone's storage (Internal storage).");
                }
                File directory = new File(path);
                if (!directory.isDirectory()) {
                    throw new IllegalStateException("Selected folder is not accessible: " + path);
                }
                out.add(directory.getAbsolutePath());
            } else {
                ClipData clip = data.getClipData();
                if (clip != null && clip.getItemCount() > 0) {
                    for (int i = 0; i < clip.getItemCount(); i++) {
                        out.add(resolvePickedFile(clip.getItemAt(i).getUri(), kind));
                    }
                } else if (data.getData() != null) {
                    out.add(resolvePickedFile(data.getData(), kind));
                } else {
                    throw new IllegalStateException("The picker returned no file.");
                }
            }
            String[] paths = out.toArray(new String[0]);
            for (String path : paths) {
                Log.i(TAG, "Picker result kind " + kind + ": " + path);
            }
            deliver(kind, paths, "");
        } catch (Exception error) {
            finishWithError(kind, error.getMessage() == null ? error.toString() : error.getMessage());
        }
    }

    private String resolvePickedFile(Uri uri, int kind) throws Exception {
        if (uri == null) {
            throw new IllegalStateException("The picker returned no file URI.");
        }
        if (kind == KIND_SAVE) {
            String path = resolveUriToPath(uri, false);
            if (path == null) {
                throw new IllegalStateException("Save location must be on phone storage. Choose Files app > Internal storage.");
            }
            File target = new File(path);
            File parent = target.getParentFile();
            if (parent == null || !parent.isDirectory()) {
                throw new IllegalStateException("Save folder is not accessible: " + path);
            }
            return target.getAbsolutePath();
        }
        String path = resolveUriToPath(uri, false);
        if (path != null) {
            File file = new File(path);
            if (file.isFile() && file.canRead()) {
                return file.getAbsolutePath();
            }
        }
        return copyToImports(uri);
    }

    private String resolveUriToPath(Uri uri, boolean tree) {
        if (uri == null) {
            return null;
        }
        String scheme = uri.getScheme();
        if ("file".equals(scheme)) {
            return uri.getPath();
        }
        if (!"content".equals(scheme)) {
            return null;
        }
        String authority = uri.getAuthority();
        String documentId = null;
        try {
            if ("com.android.externalstorage.documents".equals(authority)) {
                documentId = tree
                    ? DocumentsContract.getTreeDocumentId(uri)
                    : DocumentsContract.getDocumentId(uri);
            } else if ("com.android.providers.downloads.documents".equals(authority) && !tree) {
                documentId = DocumentsContract.getDocumentId(uri);
                if (documentId != null && documentId.startsWith("raw:")) {
                    return documentId.substring(4);
                }
            }
        } catch (Exception error) {
            Log.w(TAG, "Cannot read document id from " + uri + ": " + error.getMessage());
            return null;
        }
        if (documentId == null) {
            return null;
        }
        return documentIdToPath(documentId);
    }

    private String documentIdToPath(String documentId) {
        if (documentId == null) {
            return null;
        }
        int colon = documentId.indexOf(':');
        if (colon < 0) {
            return null;
        }
        String root = documentId.substring(0, colon);
        String relative = documentId.substring(colon + 1);
        String base;
        if (root.equalsIgnoreCase("primary")) {
            base = Environment.getExternalStorageDirectory().getAbsolutePath();
        } else if (root.equalsIgnoreCase("home")) {
            base = new File(Environment.getExternalStorageDirectory(), Environment.DIRECTORY_DOCUMENTS).getAbsolutePath();
        } else if (root.matches("[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}")) {
            base = "/storage/" + root;
        } else {
            return null;
        }
        try {
            File baseFile = new File(base);
            File target = relative.isEmpty() ? baseFile : new File(baseFile, relative);
            String basePath = baseFile.getCanonicalPath();
            String targetPath = target.getCanonicalPath();
            if (!targetPath.equals(basePath) && !targetPath.startsWith(basePath + File.separator)) {
                return null;
            }
            return targetPath;
        } catch (Exception error) {
            Log.w(TAG, "Cannot resolve storage path: " + error.getMessage());
            return null;
        }
    }

    private String copyToImports(Uri uri) throws Exception {
        String name = displayName(uri);
        if (name == null || name.trim().isEmpty()) {
            name = "imported";
        }
        name = name.replace('/', '_').replace('\\', '_').replace('\0', '_');
        if (name.length() > 120) {
            name = name.substring(name.length() - 120);
        }
        File base = getExternalFilesDir(null);
        if (base == null) {
            base = getFilesDir();
        }
        File directory = new File(base, "imports");
        if (!directory.exists() && !directory.mkdirs()) {
            throw new IllegalStateException("Cannot create import folder: " + directory.getAbsolutePath());
        }
        File target = new File(directory, name);
        if (target.exists()) {
            target = new File(directory, System.currentTimeMillis() + "_" + name);
        }
        try (InputStream input = getContentResolver().openInputStream(uri);
             FileOutputStream output = new FileOutputStream(target)) {
            if (input == null) {
                throw new IllegalStateException("Cannot open selected file: " + uri);
            }
            byte[] buffer = new byte[64 * 1024];
            int read;
            while ((read = input.read(buffer)) > 0) {
                output.write(buffer, 0, read);
            }
        } catch (Exception error) {
            //noinspection ResultOfMethodCallIgnored
            target.delete();
            throw error;
        }
        Log.i(TAG, "Copied provider file into app storage: " + target.getAbsolutePath());
        return target.getAbsolutePath();
    }

    private String displayName(Uri uri) {
        try (Cursor cursor = getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (index >= 0) {
                    return cursor.getString(index);
                }
            }
        } catch (Exception error) {
            Log.w(TAG, "Cannot query display name: " + error.getMessage());
        }
        String segment = uri.getLastPathSegment();
        return segment == null ? null : Uri.decode(segment);
    }

    private void finishWithError(int kind, String message) {
        Log.w(TAG, "Picker error kind " + kind + ": " + message);
        Toast.makeText(this, message, Toast.LENGTH_LONG).show();
        deliver(kind, new String[0], message);
    }

    private void deliver(int kind, String[] paths, String error) {
        try {
            nativeOnPickerResult(kind, paths == null ? new String[0] : paths, error == null ? "" : error);
        } catch (Throwable failure) {
            Log.e(TAG, "Native picker callback failed", failure);
        }
    }
}
