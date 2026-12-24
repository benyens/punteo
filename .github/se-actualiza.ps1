# Instala la versión anterior, le aprieta Actualizar y espera que quede abierta $env:VERSION.
$ErrorActionPreference = 'Stop'
Start-Process .\Punteo-windows.exe -ArgumentList '/S' -Wait
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
Start-Process "$env:LOCALAPPDATA\Punteo\punteo.exe"
npm install --silent --no-save playwright-core@1
if ($LASTEXITCODE) { throw 'No se pudo instalar playwright-core' }
@'
const { chromium } = require("playwright-core");
(async () => {
  let ventana;
  for (let i = 0; !ventana; i++) {
    try {
      ventana = (await chromium.connectOverCDP("http://127.0.0.1:9222")).contexts()[0].pages()[0];
    } catch (error) {
      if (i > 30) throw error;
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
  await ventana.waitForSelector("#actualizar:not([hidden])", { timeout: 60000 });
  console.log("Dice:", (await ventana.innerText("#novedad")).replace(/\s+/g, " "));
  await ventana.click("#actualizar");
  // se corta cuando la app se cierra
  await ventana.waitForSelector("#error:not([hidden])", { timeout: 120000 }).then(
    async (error) => { console.log("Error:", await error.innerText()); process.exit(1); },
    () => process.exit(0),
  );
})();
'@ | Set-Content actualizar.cjs
node actualizar.cjs
if ($LASTEXITCODE) { throw 'No se actualizó' }
foreach ($i in 1..60) {
  Start-Sleep 2
  $abierta = Get-Process punteo -ErrorAction SilentlyContinue | Select-Object -First 1
  $version = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Punteo').DisplayVersion
  if ($abierta -and $version -eq $env:VERSION) { "De $env:ANTERIOR a $version, y quedó abierta"; exit 0 }
}
throw "Quedó en $version, abierta: $([bool]$abierta)"
