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
Public Mode As String
Public TimeoutSeconds As Long
Public LastStatus As Long

Private Sub Class_Initialize()
    Mode = "direct"
    TimeoutSeconds = 60
End Sub

Private Function Quoted(ByVal value As String) As String
    If Len(value) = 0 Or InStr(value, """") Or InStr(value, "%") Or InStr(value, vbNullChar) Or Right$(value, 1) = "\" Or InStr(value, vbCr) Or InStr(value, vbLf) Then Err.Raise 5
    Quoted = """" & value & """"
End Function

Private Function RunRelay(ByVal args As String, Optional ByVal payload As String = "", Optional ByVal fmt As String = "ascii") As String
    Dim proc As Object, command As String
    LastStatus = 0
    If Not Executable Like "[A-Za-z]:\*" Then Err.Raise 5
    If Mode <> "direct" And Mode <> "host" Then Err.Raise 5
    If TimeoutSeconds < 1 Or TimeoutSeconds > 3600 Then Err.Raise 5
    If Len(Profile) > 64 Or Profile Like "*[!A-Za-z0-9_-]*" Then Err.Raise 5
    command = Quoted(Executable) & " --mode " & Mode & " --non-interactive --output " & fmt & " " & args
    command = command & " --timeout " & CStr(TimeoutSeconds)
    If Len(Profile) Then command = command & " --profile=" & Profile
    Set proc = CreateObject("WScript.Shell").Exec(command)
    If Len(payload) Then proc.StdIn.Write payload
    proc.StdIn.Close
    RunRelay = proc.StdOut.ReadAll
    Do While proc.Status = 0
        DoEvents
    Loop
    LastStatus = proc.ExitCode
    If LastStatus <> 0 Then Err.Raise vbObjectError + 520, "GraphRelay", "Request failed (exit code " & CStr(LastStatus) & ")"
End Function

Private Function ReadTable(ByVal path As String) As String
    If Left$(path, 1) <> "/" Or path Like "*[! -~]*" Then Err.Raise 5
    ReadTable = RunRelay("get -", path, "vba")
End Function

Private Function SendJson(ByVal verb As String, ByVal path As String, ByVal body As String) As String
    Dim payload As String, i As Long, n As Long, encoded As String
    If Left$(path, 1) <> "/" Or InStr(path, "\") Or InStr(path, """") Or path Like "*[! -~]*" Then Err.Raise 5
    payload = "{""method"":""" & verb & """,""path"":""" & path & """"
    If Len(body) Then payload = payload & ",""body"":" & body
    payload = payload & "}"
    For i = 1 To Len(payload)
        n = AscW(Mid$(payload, i, 1)) And &HFFFF&
        If n > 126 Then
            encoded = encoded & "\u" & Right$("0000" & Hex$(n), 4)
        Else
            encoded = encoded & Chr$(n)
        End If
    Next
    SendJson = RunRelay("request --body - --yes", encoded)
End Function

Public Function Post(ByVal path As String, ByVal body As String) As String
    Post = SendJson("POST", path, body)
End Function
Public Function Patch(ByVal path As String, ByVal body As String) As String
    Patch = SendJson("PATCH", path, body)
End Function
Public Function PutJson(ByVal path As String, ByVal body As String) As String
    PutJson = SendJson("PUT", path, body)
End Function
Public Function Delete(ByVal path As String) As String
    Delete = SendJson("DELETE", path, "")
End Function
Public Function Upload(ByVal path As String, ByVal file As String, Optional ByVal session As String = "") As String
    Dim args As String
    If Left$(path, 1) <> "/" Or Not file Like "[A-Za-z]:\*" Then Err.Raise 5
    args = "upload " & Quoted(path) & " " & Quoted(file) & " --yes"
    If Len(session) Then args = args & " --session --state=" & Quoted(session)
    Upload = RunRelay(args)
End Function
Public Function Download(ByVal path As String, ByVal file As String, Optional ByVal stream As Boolean = False) As String
    If Left$(path, 1) <> "/" Or Not file Like "[A-Za-z]:\*" Then Err.Raise 5
    Download = RunRelay("download " & Quoted(path) & " " & Quoted(file) & IIf(stream, " --stream", ""))
End Function
Public Function HostStart() As String
    HostStart = RunRelay("host start")
    Mode = "host"
End Function
Public Function HostStop() As String
    HostStop = RunRelay("host stop")
    Mode = "direct"
End Function
Public Function AuthStatus() As String
    AuthStatus = RunRelay("auth status")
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
