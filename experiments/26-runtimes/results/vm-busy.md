## 移除原本的 VC

```
x64 先更新: 0 (12.4 s)
x86 先更新: 0 (9.8 s)
移除 x64: 0 (2.7 s)
移除 x86: 0 (2.6 s)
  dll x64=False x86=False
  folder=
```

## 沒有 VC 時第一次安裝 x64

```
結束代碼: 0 (3.1 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  dll x64=True x86=False
  folder=
```

## 安裝 .NET 的同時安裝 VC x86

```
VC 在 5.8 秒開始，.NET 已經結束: False
VC 結束代碼: 0 (9.8 s)，在 15.6 秒結束
.NET 結束代碼: 0，使用 12.8 秒
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry64 dotnet x64: InstallLocation= desktop=
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 dotnet x64: InstallLocation=C:\Program Files\dotnet\ desktop=10.0.16
  Registry32 vc x86: Installed=1 Version=v14.52.37025.00
  dll x64=True x86=True
  folder=10.0.16
```
