$ErrorActionPreference = 'Stop'

$buildTools = 'E:\Android\sdk\build-tools\35.0.0'
$androidJar = 'E:\Android\sdk\platforms\android-34\android.jar'
$fixtureDir = $PSScriptRoot
$workDir    = 'D:\andromeda-data\tmp\smoke-build'
$outDir     = Join-Path $fixtureDir 'dist'

New-Item -ItemType Directory -Force -Path $workDir, "$workDir\classes", $outDir | Out-Null

$aapt2     = Join-Path $buildTools 'aapt2.exe'
$d8        = Join-Path $buildTools 'd8.bat'
$zipalign  = Join-Path $buildTools 'zipalign.exe'
$apksigner = Join-Path $buildTools 'apksigner.bat'

& $aapt2 link `
    -I $androidJar `
    --manifest (Join-Path $fixtureDir 'AndroidManifest.xml') `
    -o (Join-Path $workDir 'base.apk') `
    --java (Join-Path $workDir 'gen') `
    --auto-add-overlay

javac --release 11 -classpath $androidJar -d (Join-Path $workDir 'classes') (Join-Path $fixtureDir 'src\dev\andromeda\smoke\MainActivity.java')

$classFiles = Get-ChildItem (Join-Path $workDir 'classes') -Recurse -Filter '*.class' | ForEach-Object { $_.FullName }
& $d8 --min-api 26 --lib $androidJar --output $workDir $classFiles

Add-Type -AssemblyName System.IO.Compression.FileSystem
$unsignedApk = Join-Path $workDir 'unsigned.apk'
Copy-Item (Join-Path $workDir 'base.apk') $unsignedApk -Force
$zip = [System.IO.Compression.ZipFile]::Open($unsignedApk, 'Update')
try {
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $workDir 'classes.dex'), 'classes.dex') | Out-Null
}
finally {
    $zip.Dispose()
}

$alignedApk = Join-Path $workDir 'aligned.apk'
& $zipalign -f 4 $unsignedApk $alignedApk

$keystore = Join-Path $workDir 'debug.keystore'
if (-not (Test-Path $keystore)) {
    keytool -genkeypair -v -keystore $keystore -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -storepass android -keypass android -dname "CN=Andromeda Debug,O=Andromeda,C=US" | Out-Null
}

$finalApk = Join-Path $outDir 'andromeda-smoke.apk'
& $apksigner sign --ks $keystore --ks-pass pass:android --key-pass pass:android --out $finalApk $alignedApk

Write-Output "Built smoke APK: $finalApk ($([math]::Round((Get-Item $finalApk).Length/1KB, 1)) KB)"

