while ($true) {
  $o = Get-CimInstance Win32_OperatingSystem
  $q = Get-Process qa* -ErrorAction SilentlyContinue
  $ws = [int](($q | Measure-Object WorkingSet64 -Sum).Sum / 1MB)
  $pv = [int](($q | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
  $cpu = [int](($q | Measure-Object CPU -Sum).Sum)
  $th = ($q | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum
  "$(Get-Date -Format HH:mm:ss) free $([int]($o.FreePhysicalMemory / 1024)) MB, commit free $([int]($o.FreeVirtualMemory / 1024)) MB, test $ws MB, private $pv MB, cpu $cpu s, threads $th" | Add-Content memory.txt
  Start-Sleep 10
}
