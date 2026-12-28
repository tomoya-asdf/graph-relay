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

' WScript の文字コードに依存しないよう、UTF-16 の各単位を4桁で送る。
Private Function EncodeText(ByVal value As String) As String
    Dim i As Long, result As String
    result = Space$(4 * Len(value))
    For i = 1 To Len(value)
        Mid$(result, 4 * i - 3, 4) = Right$("0000" & Hex$(AscW(Mid$(value, i, 1))), 4)
    Next i
    EncodeText = result
End Function

Private Function FieldLine(ByVal key As String, ByVal value As Variant) As String
    Dim cell As String, number As String
    If Len(key) = 0 Then Err.Raise 5
    Select Case VarType(value)
        Case vbEmpty, vbNull
            cell = "z"
        Case vbBoolean
            cell = IIf(value, "b1", "b0")
        Case vbString
            cell = "s" & EncodeText(CStr(value))
        Case vbByte, vbInteger, vbLong, vbSingle, vbDouble, vbCurrency, vbDecimal
            number = Trim$(Str$(value))
            If Left$(number, 1) = "." Then number = "0" & number
            If Left$(number, 2) = "-." Then number = "-0" & Mid$(number, 2)
            cell = "n" & number
        Case Else
            Err.Raise 5
    End Select
    FieldLine = vbCrLf & EncodeText(key) & vbTab & cell
End Function

' 辞書、キーと値を交互に並べた配列、Excel の2列の範囲を受け付ける。
Private Function FieldLines(ByVal values As Variant) As String
    Dim key As Variant, result As String, i As Long, first As Long, isTable As Boolean
    If IsObject(values) Then
        If TypeName(values) = "Range" Then
            If values.Areas.Count <> 1 Or values.Columns.Count <> 2 Then Err.Raise 5
            FieldLines = FieldLines(values.Value2)
            Exit Function
        End If
        For Each key In values.Keys
            result = result & FieldLine(CStr(key), values.Item(key))
        Next key
    ElseIf IsArray(values) Then
        On Error Resume Next
        Err.Clear
        first = LBound(values, 2)
        isTable = (Err.Number = 0)
        Err.Clear
        On Error GoTo 0
        If isTable Then
            If UBound(values, 2) <> first + 1 Then Err.Raise 5
            For i = LBound(values, 1) To UBound(values, 1)
                result = result & FieldLine(CStr(values(i, first)), values(i, first + 1))
            Next i
        Else
            If (UBound(values) - LBound(values) + 1) Mod 2 <> 0 Then Err.Raise 5
            For i = LBound(values) To UBound(values) Step 2
                result = result & FieldLine(CStr(values(i)), values(i + 1))
            Next i
        End If
    ElseIf VarType(values) = vbString Then
        ' 旧版で指定した本文は加工せず CLI に委ねる。
        If Len(values) Then result = vbCrLf & vbTab & "j" & EncodeText(CStr(values))
    ElseIf Not IsEmpty(values) Then
        Err.Raise 5
    End If
    FieldLines = result
End Function

Private Function SendFields(ByVal verb As String, ByVal path As String, ByVal values As Variant, ByVal fields As Variant) As Variant
    Dim payload As String, result As String
    If Left$(path, 1) <> "/" Then Err.Raise 5
    If Not IsEmpty(fields) And Not IsArray(fields) Then Err.Raise 5
    payload = verb & vbTab & EncodeText(path) & FieldLines(values)
    If VarType(values) = vbString Then
        SendFields = RunRelay("request --input vba --yes", payload)
    Else
        result = RunRelay("request --input vba --yes", payload, "vba")
        SendFields = ParseRows(result, fields)
    End If
End Function

Public Function Post(ByVal path As String, ByVal values As Variant, Optional ByVal fields As Variant) As Variant
    If IsMissing(fields) Then fields = Empty
    Post = SendFields("POST", path, values, fields)
End Function

Public Function Patch(ByVal path As String, ByVal values As Variant, Optional ByVal fields As Variant) As Variant
    If IsMissing(fields) Then fields = Empty
    Patch = SendFields("PATCH", path, values, fields)
End Function

Public Function PutFields(ByVal path As String, ByVal values As Variant, Optional ByVal fields As Variant) As Variant
    If IsMissing(fields) Then fields = Empty
    PutFields = SendFields("PUT", path, values, fields)
End Function

Public Function PutJson(ByVal path As String, ByVal body As String) As String
    PutJson = SendFields("PUT", path, body, Empty)
End Function

Public Function Delete(ByVal path As String) As String
    Delete = SendFields("DELETE", path, "", Empty)
End Function

Public Function IsAuthenticated() As Boolean
    Dim rows As Variant
    rows = ParseRows(RunRelay("auth status", "", "vba"), Array("authenticated"))
    If Not IsEmpty(rows) Then IsAuthenticated = (rows(1, 1) = "true")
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

' タブ区切りの各列を UTF-16 の文字列に戻す。
Private Function DecodeField(ByVal encoded As String) As String
    Dim i As Long, result As String
    If Left$(encoded, 1) <> "u" Or Len(encoded) Mod 4 <> 1 Then Err.Raise 5
    result = Space$((Len(encoded) - 1) \ 4)
    For i = 1 To Len(result)
        Mid$(result, i, 1) = ChrW(CLng("&H" & Mid$(encoded, 4 * i - 2, 4) & "&"))
    Next i
    DecodeField = result
End Function

' 1 始まりの二次元配列で返す。該当行がない場合は Empty を返す。
Public Function GetRows(ByVal path As String, ByVal fields As Variant) As Variant
    GetRows = ParseRows(ReadTable(path), fields)
End Function

Private Function ParseRows(ByVal rawText As String, ByVal fields As Variant) As Variant
    Dim lines As Variant, parts As Variant, data() As Variant
    Dim columns As Object, i As Long, j As Long, count As Long, key As String
    rawText = Replace(rawText, vbCr, "")
    If Right$(rawText, 1) = vbLf Then rawText = Left$(rawText, Len(rawText) - 1)
    If Len(rawText) = 0 Then Exit Function
    lines = Split(rawText, vbLf)
    If UBound(lines) = 0 Then Exit Function
    Set columns = CreateObject("Scripting.Dictionary")
    parts = Split(lines(0), vbTab)
    For j = 0 To UBound(parts)
        columns.Add DecodeField(parts(j)), j
    Next j
    If IsEmpty(fields) Then fields = columns.Keys
    count = UBound(fields) - LBound(fields) + 1
    If count < 1 Then Err.Raise 5
    ReDim data(1 To UBound(lines), 1 To count)
    For i = 1 To UBound(lines)
        parts = Split(lines(i), vbTab)
        For j = 1 To count
            key = CStr(fields(LBound(fields) + j - 1))
            If columns.Exists(key) Then data(i, j) = DecodeField(parts(columns(key)))
        Next j
    Next i
    ParseRows = data
End Function
