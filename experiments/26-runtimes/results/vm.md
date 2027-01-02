## 一開始的狀態

```
Registry64 vc x64: Installed=1 Version=v14.36.32532.00
  Registry32 vc x64: Installed=1 Version=v14.36.32532.00
  Registry32 vc x86: Installed=1 Version=v14.36.32532.00
  dll x64=True x86=True
  folder=
```

## 簽章，虛擬機沒有網路

```
vc-x64.exe: Valid | CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US | CN=Microsoft Code Signing PCA 2024, O=Microsoft Corporation, C=US
vc-x86.exe: Valid | CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US | CN=Microsoft Code Signing PCA 2024, O=Microsoft Corporation, C=US
vc-x64-old.exe: Valid | CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US | CN=Microsoft Code Signing PCA 2011, O=Microsoft Corporation, L=Redmond, S=Washington, C=US
desktop-x64.exe: Valid | CN=.NET, O=Microsoft Corporation, L=Redmond, S=Washington, C=US | CN=Microsoft Code Signing PCA 2024, O=Microsoft Corporation, C=US
改過一個位元組: HashMismatch | CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US | CN=Microsoft Code Signing PCA 2024, O=Microsoft Corporation, C=US
```

## 一般權限執行，權限確認視窗沒有人回應

```
elevated=False
結束代碼: timeout (21.3 s)
consent 數量: 1
  Registry64 vc x64: Installed=1 Version=v14.36.32532.00
  Registry32 vc x64: Installed=1 Version=v14.36.32532.00
  Registry32 vc x86: Installed=1 Version=v14.36.32532.00
  dll x64=True x86=True
  folder=
```

## 保持開啟時能不能替換，並安裝 VC x64

```
改名: 被拒絕
刪除: 被拒絕
寫入: 被拒絕
結束代碼: 0 (17.5 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x86: Installed=1 Version=v14.36.32532.00
  dll x64=True x86=True
  folder=
```

## 再安裝一次相同的版本

```
結束代碼: 0 (1.4 s)
```

## 已經有新版時安裝舊版

```
舊版的版本: 14.44.35211.0
結束代碼: 1638 (1.5 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x86: Installed=1 Version=v14.36.32532.00
  dll x64=True x86=True
  folder=
```

## 其他安裝工作佔用時安裝 VC x86

```
結束代碼: 0 (17.6 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x86: Installed=1 Version=v14.52.37025.00
  dll x64=True x86=True
  folder=
```

## 安裝 VC x86

```
結束代碼: 0 (1.7 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x86: Installed=1 Version=v14.52.37025.00
  dll x64=True x86=True
  folder=
```

## 安裝 .NET 桌面執行階段

```
結束代碼: 0 (23.1 s)
再一次: 0 (2 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry64 dotnet x64: InstallLocation= desktop=
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 dotnet x64: InstallLocation=C:\Program Files\dotnet\ desktop=10.0.16
  Registry32 vc x86: Installed=1 Version=v14.52.37025.00
  dll x64=True x86=True
  folder=10.0.16
```

## 移除 .NET 桌面執行階段

```
結束代碼: 0 (16.1 s)
  Registry64 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x64: Installed=1 Version=v14.52.37025.00
  Registry32 vc x86: Installed=1 Version=v14.52.37025.00
  dll x64=True x86=True
  folder=
```

## 損壞的安裝程式

```
結束代碼: -1073741795 (3.3 s)
```

## 移除 VC x64

```
結束代碼: 0 (3.7 s)
  Registry32 vc x86: Installed=1 Version=v14.52.37025.00
  dll x64=False x86=True
  folder=
```
