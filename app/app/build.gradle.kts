plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.vishare.app"
    compileSdk {
        version = release(37)
    }

    defaultConfig {
        applicationId = "dev.vishare.app"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        release {
            optimization {
                enable = true
                packageScope = setOf("androidx.**", "kotlin.**", "kotlinx.**")
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    buildFeatures {
        compose = true
    }
}

// --- ViShare PoC: Rust FFI (cargo-ndk + uniffi-bindgen library mode) ---
val rustWorkspace = rootProject.projectDir.parentFile
val jniLibsDir = layout.projectDirectory.dir("src/main/jniLibs")
val kotlinSourcesDir = layout.projectDirectory.dir("src/main/java")
val rustAndroidTriple = "aarch64-linux-android"

val buildRust by tasks.registering(Exec::class) {
    group = "vishare"
    description = "Build libvishare_ffi.so (arm64-v8a) vào jniLibs qua cargo-ndk"
    workingDir = rustWorkspace
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a",
        "-o", jniLibsDir.asFile.absolutePath,
        "build", "-p", "vishare-ffi", "--lib",
    )
}

val generateUniffiBindings by tasks.registering(Exec::class) {
    group = "vishare"
    description = "Sinh Kotlin binding từ libvishare_ffi.so (UniFFI library mode)"
    dependsOn(buildRust)
    workingDir = rustWorkspace
    commandLine(
        "cargo", "run", "-p", "vishare-ffi", "--features", "uniffi/cli",
        "--bin", "uniffi-bindgen", "--",
        "generate", "--library", "target/$rustAndroidTriple/debug/libvishare_ffi.so",
        "--language", "kotlin",
        "--out-dir", kotlinSourcesDir.asFile.absolutePath,
    )
}

tasks.named("preBuild") { dependsOn(generateUniffiBindings) }

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.kotlinx.coroutines.core)
    // UniFFI Kotlin binding gọi native qua JNA, không phải JNI (dependencies.md §5)
    implementation("net.java.dev.jna:jna:5.12.0@aar")
    testImplementation(libs.junit)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.espresso.core)
    androidTestImplementation(libs.androidx.junit)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
    debugImplementation(libs.androidx.compose.ui.tooling)
}