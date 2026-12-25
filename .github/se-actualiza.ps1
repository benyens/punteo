# Instala la versión anterior, le aprieta Actualizar y espera que quede abierta $env:VERSION.
$ErrorActionPreference = 'Stop'
Start-Process .\Punteo-windows.exe -ArgumentList '/S' -Wait
$vieja = Start-Process "$env:LOCALAPPDATA\Punteo\punteo.exe" -PassThru

# el botón se busca como lo haría un lector de pantalla
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$raiz = [System.Windows.Automation.AutomationElement]::RootElement
$deLaApp = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ProcessIdProperty), $vieja.Id
$conNombre = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::NameProperty), 'Actualizar'
$boton = $null
foreach ($i in 1..40) {
  Start-Sleep 2
  $ventana = $raiz.FindFirst('Children', $deLaApp)
  if ($ventana) { $boton = $ventana.FindFirst('Descendants', $conNombre) }
  if ($boton) { break }
}
if (-not $boton) {
  if ($ventana) { $ventana.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } }
  throw 'No apareció el botón Actualizar'
}
$boton.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
'Apretado'
function Ver { $ventana.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique }
foreach ($i in 1..12) { Start-Sleep 3; "--- $($i*3) s"; try { (Ver | Select-Object -First 12) -join ' | ' } catch { "$_" }; Get-ChildItem "$env:APPDATA\io.github.benyens.punteo" -Recurse -Depth 1 -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName) $($_.Length)" }; Get-Process | Where-Object { $_.Name -match 'punteo|nsis|Au_' } | ForEach-Object { "$($_.Id) $($_.Name)" } }

foreach ($i in 1..60) {
  Start-Sleep 2
  $abierta = Get-Process punteo -ErrorAction SilentlyContinue | Where-Object Id -ne $vieja.Id | Select-Object -First 1
  $version = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Punteo').DisplayVersion
  if ($abierta -and $version -eq $env:VERSION) { "De $env:ANTERIOR a $version, y quedó abierta"; exit 0 }
}
throw "Quedó en $version; la vieja se cerró: $($vieja.HasExited); hay una nueva abierta: $([bool]$abierta)"
