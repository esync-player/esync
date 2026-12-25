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
# The page calls these through window.eSyncAndroid.
-keepclassmembers class dev.rbsync.app.MainActivity$Bridge {
    @android.webkit.JavascriptInterface <methods>;
}
-keepattributes JavascriptInterface

# The player's controls call into the Rust library by these names.
-keep class dev.rbsync.app.EsyncNative {
    native <methods>;
}

# Rust calls these back by name (the DJ's voice, the iPod on the USB port).
-keep class dev.rbsync.app.EsyncNative {
    public static java.lang.String speakToFile(java.lang.String, java.lang.String);
    public static java.lang.String ipod*(...);
}

# Made by class, not by name in the manifest (see Engine.kt).
-keep class dev.rbsync.app.EngineHost { <init>(); }
