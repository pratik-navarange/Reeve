plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}
android {
    namespace = "com.reeve.app"
    compileSdk = 34
    defaultConfig {
        applicationId = "com.reeve.app"
        minSdk = 26
        targetSdk = 34
        // VERSION file badlo => app ke About mein wahi dikhega. versionCode GitHub run number se badhta hai.
        versionCode = 100 + (System.getenv("GITHUB_RUN_NUMBER")?.toIntOrNull() ?: 1)
        versionName = rootProject.file("VERSION").readText().trim()
        ndk { abiFilters += listOf("arm64-v8a") }
    }
    signingConfigs {
        create("reeve") {
            storeFile = file("../reeve.jks"); storePassword = "reeve123"; keyAlias = "reeve"; keyPassword = "reeve123"
        }
    }
    buildTypes {
        debug { signingConfig = signingConfigs.getByName("reeve") }
        release {
            signingConfig = signingConfigs.getByName("reeve")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    kotlinOptions { jvmTarget = "17" }
    lint { checkReleaseBuilds = false; abortOnError = false }
    packaging { resources { excludes += setOf("META-INF/*.kotlin_module", "META-INF/*.version", "kotlin/**", "DebugProbesKt.bin") } }
}
