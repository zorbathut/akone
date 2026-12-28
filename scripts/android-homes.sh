# The Android tools' homes under one directory, `$AKONE_ANDROID_ROOT` (default `~/Android`): the SDK, the JDK, and Gradle's and the emulator's own. Sourced by `android-env.sh`, which adds the NDK, its linkers and the PATH, and by `android-sign.sh`, which needs only the SDK's build-tools and the JDK.

android_root=${AKONE_ANDROID_ROOT:-$HOME/Android}
export ANDROID_HOME="$android_root/Sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export JAVA_HOME="$android_root/jdk-17"
export GRADLE_USER_HOME="$android_root/gradle"
export ANDROID_AVD_HOME="$android_root/avd"
unset android_root
