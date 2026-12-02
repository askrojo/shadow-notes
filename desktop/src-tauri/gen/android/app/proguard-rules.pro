# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile
# The Rust library calls back into these by name (JNI), and WorkManager creates the worker by name.
-keep class app.shadow.notepad.SyncNative { *; }
-keep class app.shadow.notepad.SyncWorker { *; }

# WorkManager's database (Room) and startup are created by reflection; R8's full mode
# strips their no-argument constructors otherwise (the app then crashes on start).
-keep class * extends androidx.room.RoomDatabase { <init>(); }
-keep class androidx.work.impl.** { *; }
-keep class * implements androidx.startup.Initializer { <init>(); }
