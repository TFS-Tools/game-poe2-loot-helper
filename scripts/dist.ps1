# Builds both versions into "release": one portable exe, and a folder with normal files (also as a zip).
# Needs Rust and the Visual Studio C++ build tools. Start: powershell -ExecutionPolicy Bypass -File scripts\dist.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$native = "$root\native"
$release = "$root\release"
$version = [regex]::Match((Get-Content "$native\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$name = "PoE2-Build-Companion-$version"

# LuaJIT's build script does not work while this variable is set.
Remove-Item Env:NoDefaultCurrentDirectoryInExePath -ErrorAction SilentlyContinue
function Invoke-Build([string[]]$features) {
    # cargo writes its progress to the error stream; that is not an error.
    $ErrorActionPreference = 'Continue'
    & cargo build --release --locked -p companion --manifest-path "$native\Cargo.toml" @features
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
}
New-Item -ItemType Directory -Force $release | Out-Null

Invoke-Build '--features', 'portable'
Copy-Item "$native\target\release\companion.exe" "$release\$name.exe" -Force

Invoke-Build
$folder = "$release\$name"
if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
New-Item -ItemType Directory "$folder\pob" | Out-Null
Copy-Item "$native\target\release\companion.exe" "$folder\PoE2 Build Companion.exe"
Copy-Item "$root\LICENSE" "$folder\LICENSE.txt"
Copy-Item "$native\app\licenses.txt" $folder

# The same files as in native\engine\build.rs: the Lua code and data of Path of Building, without pictures and tools.
$pob = "$root\vendor\PathOfBuilding-PoE2"
Copy-Item "$pob\LICENSE.md" "$folder\pob"
foreach ($part in 'src', 'runtime\lua') {
    & robocopy "$pob\$part" "$folder\pob\$part" /E /NFL /NDL /NJH /NJS /NP /XD "$pob\src\Assets" "$pob\src\Export" /XF *.png *.jpg *.zst *.md .git* | Out-Null
    if ($LASTEXITCODE -ge 8) { throw 'The files of Path of Building could not be copied.' }
}
Compress-Archive $folder "$release\$name.zip" -Force
Get-ChildItem $release -File | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } } | Format-Table -AutoSize | Out-Host
exit 0
