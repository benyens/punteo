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

# y se aprieta con el mouse, con la ventana entera dentro de la pantalla
Add-Type -Namespace Win -Name Raton -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int ancho, int alto, bool pintar);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint que, uint x, uint y, uint dato, UIntPtr extra);
'@
$h = [IntPtr]$ventana.Current.NativeWindowHandle
[void][Win.Raton]::MoveWindow($h, 0, 0, 1000, 720, $true)
[void][Win.Raton]::SetForegroundWindow($h)
Start-Sleep 3
$donde = $boton.Current.BoundingRectangle
"El botón está en $donde"
[void][Win.Raton]::SetCursorPos($donde.X + $donde.Width / 2, $donde.Y + $donde.Height / 2)
Start-Sleep 1
[Win.Raton]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
[Win.Raton]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
'Apretado'

function Dice {
  $ventana.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) |
    ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique
}
foreach ($i in 1..5) { Start-Sleep 2; try { (Dice) -join ' | ' } catch { "$_" } }
foreach ($i in 1..60) {
  Start-Sleep 2
  $abierta = Get-Process punteo -ErrorAction SilentlyContinue | Where-Object Id -ne $vieja.Id | Select-Object -First 1
  $version = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Punteo').DisplayVersion
  if ($abierta -and $version -eq $env:VERSION) { "De $env:ANTERIOR a $version, y quedó abierta"; exit 0 }
}
throw "Quedó en $version; la vieja se cerró: $($vieja.HasExited); hay una nueva abierta: $([bool]$abierta)"
