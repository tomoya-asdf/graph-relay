VERSION 1.0 CLASS
BEGIN
  MultiUse = -1
END
Attribute VB_Name = "GraphRelayClient"
Attribute VB_GlobalNameSpace = False
Attribute VB_Creatable = False
Attribute VB_PredeclaredId = False
Attribute VB_Exposed = False
Option Explicit

Public Executable As String
Public Profile As String
Public TimeoutSeconds As Long
Public LastStatus As Long

Private Sub Class_Initialize()
    TimeoutSeconds = 60
End Sub

Private Function ReadTable(ByVal path As String) As String
    Dim proc As Object, command As String
    LastStatus = 0
    If Not Executable Like "[A-Za-z]:\*" Or InStr(Executable, """") Or InStr(Executable, "%") Then Err.Raise 5
    If TimeoutSeconds < 1 Or TimeoutSeconds > 3600 Then Err.Raise 5
    If Len(Profile) > 64 Or Profile Like "*[!A-Za-z0-9_-]*" Then Err.Raise 5
    If Left$(path, 1) <> "/" Or path Like "*[! -~]*" Then Err.Raise 5, "GraphRelay", "Use an ASCII or URL-encoded path"

    command = """" & Executable & """ --mode direct --non-interactive --output vba get -"
    command = command & " --timeout " & CStr(TimeoutSeconds)
    If Len(Profile) Then command = command & " --profile=" & Profile
    Set proc = CreateObject("WScript.Shell").Exec(command)
    proc.StdIn.Write path
    proc.StdIn.Close
    ReadTable = proc.StdOut.ReadAll
    LastStatus = proc.ExitCode
    If LastStatus <> 0 Then
        Err.Raise vbObjectError + 520, "GraphRelay", "GET failed (exit code " & CStr(LastStatus) & ")"
    End If
End Function

' The CLI writes tab-separated fields with ASCII-encoded UTF-16 units.
Private Function DecodeField(ByVal encoded As String) As String
    Dim i As Long, result As String
    If Left$(encoded, 1) <> "u" Or Len(encoded) Mod 4 <> 1 Then Err.Raise 5
    result = Space$((Len(encoded) - 1) \ 4)
    For i = 1 To Len(result)
        Mid$(result, i, 1) = ChrW(CLng("&H" & Mid$(encoded, 4 * i - 2, 4) & "&"))
    Next i
    DecodeField = result
End Function

' Return a 1-based row/column array, or Empty for an empty page.
Public Function GetRows(ByVal path As String, ByVal fields As Variant) As Variant
    Dim lines As Variant, parts As Variant, rawText As String, data() As Variant
    Dim columns As Object, i As Long, j As Long, count As Long, key As String
    count = UBound(fields) - LBound(fields) + 1
    If count < 1 Then Err.Raise 5
    rawText = Replace(ReadTable(path), vbCr, "")
    If Right$(rawText, 1) = vbLf Then rawText = Left$(rawText, Len(rawText) - 1)
    If Len(rawText) = 0 Then Exit Function
    lines = Split(rawText, vbLf)
    If UBound(lines) = 0 Then Exit Function
    Set columns = CreateObject("Scripting.Dictionary")
    parts = Split(lines(0), vbTab)
    For j = 0 To UBound(parts)
        columns.Add DecodeField(parts(j)), j
    Next j
    ReDim data(1 To UBound(lines), 1 To count)
    For i = 1 To UBound(lines)
        parts = Split(lines(i), vbTab)
        For j = 1 To count
            key = CStr(fields(LBound(fields) + j - 1))
            If columns.Exists(key) Then data(i, j) = DecodeField(parts(columns(key)))
        Next j
    Next i
    GetRows = data
End Function
