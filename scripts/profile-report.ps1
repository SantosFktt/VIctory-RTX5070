param([string]$Prof = "$env:TEMP\victory-prof.txt", [string]$Exe = 'C:\gta6\VIctory-RTX5070\target\diag\victory.exe', [int]$Top = 30, [string]$Threads = 'victory-list|victory-submit|victory-relay|victory-wide|victory-late', [switch]$Inclusive)
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Sym {
  [DllImport("dbghelp.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern bool SymInitializeW(IntPtr h, string path, bool invade);
  [DllImport("dbghelp.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern ulong SymLoadModuleExW(IntPtr h, IntPtr f, string img, string mod, ulong b, uint sz, IntPtr d, uint fl);
  [DllImport("dbghelp.dll", SetLastError=true)] public static extern uint SymSetOptions(uint o);
  [DllImport("dbghelp.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern bool SymFromAddrW(IntPtr h, ulong a, out ulong d, IntPtr info);
  public static string Name(IntPtr h, ulong a) {
    IntPtr buf = Marshal.AllocHGlobal(88 + 2048*2);
    try { for (int i = 0; i < 88 + 4096; i++) Marshal.WriteByte(buf, i, 0);
      Marshal.WriteInt32(buf, 0, 88); Marshal.WriteInt32(buf, 80, 2000);
      ulong d; if (!SymFromAddrW(h, a, out d, buf)) return null;
      int len = Marshal.ReadInt32(buf, 76); return Marshal.PtrToStringUni(new IntPtr(buf.ToInt64() + 84), len);
    } finally { Marshal.FreeHGlobal(buf); } }
}
'@
$h = [IntPtr]1234
[void][Sym]::SymSetOptions(0x2 -bor 0x10)
[void][Sym]::SymInitializeW($h, (Split-Path $Exe), $false)
$base = [Sym]::SymLoadModuleExW($h, [IntPtr]::Zero, $Exe, $null, 0x10000000, 0, [IntPtr]::Zero, 0)
$names = @{}
foreach ($l in Select-String -Path $Prof -Pattern '^thread ') { $f = $l.Line -split ' ', 6; $names[$f[1]] = $f[5] }
$self = @{}; $total = 0
$cache = @{}
function N($fr) {
  if ($cache.ContainsKey($fr)) { return $cache[$fr] }
  $n = $fr
  if ($fr -match '^victory\.exe\+0x([0-9a-f]+)$') { $s = [Sym]::Name($h, [uint64]0x10000000 + [Convert]::ToUInt64($Matches[1], 16)); if ($s) { $n = $s } }
  $cache[$fr] = $n; $n
}
foreach ($l in [IO.File]::ReadLines($Prof)) {
  if (-not $l.StartsWith('stack ')) { continue }
  $p = $l.Split(' ', 5); $tn = $names[$p[1]]
  if ($tn -notmatch $Threads) { continue }
  $c = [int]$p[3]; $fr = $p[4].TrimEnd(';').Split(';')
  $total += $c
  if ($Inclusive) {
    $seen = @{}
    foreach ($f in $fr) { if ($f -like 'victory.exe*') { $n = N $f; if (-not $seen[$n]) { $seen[$n] = 1; $self[$n] += $c } } }
  } else {
    # innermost frame, but name the first victory.exe frame for system calls
    $first = $fr[0]; $vic = ($fr | Where-Object { $_ -like 'victory.exe*' } | Select-Object -First 1)
    $k = if ($first -like 'victory.exe*') { N $first } else { "$( ($first -split '\+')[0] ) <- $(if ($vic) { N $vic })" }
    $self[$k] += $c
  }
}
"total samples $total"
$self.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First $Top | ForEach-Object { '{0,6} {1,5:P1} {2}' -f $_.Value, ($_.Value / $total), $_.Key }
