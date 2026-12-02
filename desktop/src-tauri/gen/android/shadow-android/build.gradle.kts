import org.jetbrains.kotlin.gradle.dsl.JvmTarget

// The shadow-android plugin (plan §1): everything Android-specific the app needs
// from Kotlin, in one place. The folder picker and its grant, SafStorage's Kotlin
// half (DocumentsContract, called from Rust over JNI), edge-to-edge insets for the
// page, status-bar appearance, Back, haptics and the multicast lock.
plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "app.shadow.android"
    compileSdk = 37
    defaultConfig {
        minSdk = 30
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.16.0")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("androidx.webkit:webkit:1.14.0")
}
