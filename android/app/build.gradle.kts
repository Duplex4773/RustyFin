plugins {
    id("com.android.application") version "8.13.2"
    id("org.jetbrains.kotlin.android") version "2.2.21"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.21"
}

val nativeHdr = providers.gradleProperty("rustyfinNativeHdr").orElse("false").get().toBoolean()
val releaseJnaAar = providers.gradleProperty("rustyfinReleaseJnaAar")
val sharedVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../VERSION"))
    .asText.get().trim()
require(Regex("(0|[1-9][0-9]*)(\\.(0|[1-9][0-9]*)){2}").matches(sharedVersion) &&
    sharedVersion.split('.').all { (it.toIntOrNull() ?: Int.MAX_VALUE) <= 65535 }) {
    "VERSION must have three components that fit in 16 bits."
}
val hotfix = providers.gradleProperty("rustyfinHotfix").orNull
require(hotfix == null || Regex("[1-9][0-9]*").matches(hotfix)) {
    "rustyfinHotfix must be a positive build counter without leading zeros."
}
if (nativeHdr) layout.buildDirectory.set(layout.projectDirectory.dir("build/native-hdr"))

android {
    namespace = "org.rustyfin.app"
    compileSdk = 36

    defaultConfig {
        applicationId = if (nativeHdr) "org.rustyfin.app.hdr" else "org.rustyfin.app"
        buildConfigField("boolean", "NATIVE_HDR_PROTOTYPE", nativeHdr.toString())
        manifestPlaceholders["appLabel"] = if (nativeHdr) "RustyFin HDR Prototype" else "RustyFin"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = if (hotfix == null) sharedVersion else "$sharedVersion.$hotfix"
        ndk.abiFilters += providers.gradleProperty("rustyfinAbis")
            .orElse("arm64-v8a,x86_64").get().split(",")
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets["main"].apply {
        java.srcDir(layout.projectDirectory.dir("build/generated/bindings"))
        jniLibs.srcDir(layout.projectDirectory.dir(if (nativeHdr) "build/generated/hdrJniLibs" else "build/generated/jniLibs"))
        assets.srcDir(layout.projectDirectory.dir("build/generated/brand"))
    }
}

kotlin {
    jvmToolchain(21)
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.08.00"))
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.9.4")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core:1.7.8")
    implementation("com.google.android.gms:play-services-cast-framework:22.3.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
    if (releaseJnaAar.isPresent) {
        implementation(files(releaseJnaAar.get()))
    } else {
        implementation("net.java.dev.jna:jna:5.17.0@aar")
    }
}
