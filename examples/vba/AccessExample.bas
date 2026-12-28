Attribute VB_Name = "AccessExample"
Option Explicit

Public Function GetMailRows(ByVal exePath As String) As Variant
    Dim graph As New GraphRelayClient
    graph.Executable = exePath
    graph.Profile = "work"
    GetMailRows = graph.GetRows("/me/messages?$select=id,subject&$top=10", Array("id", "subject"))
End Function

Public Sub ShowMail()
    Dim rows As Variant, i As Long
    rows = GetMailRows("C:\Tools\GraphRelay\grelay.exe")
    If IsEmpty(rows) Then Exit Sub
    For i = 1 To UBound(rows, 1)
        Debug.Print rows(i, 1), rows(i, 2)
    Next i
End Sub

Public Sub MarkAsRead(ByVal messageId As String)
    ' 更新対象にはメールの ID を渡す。Mail.ReadWrite が必要。
    Dim graph As New GraphRelayClient, rows As Variant
    graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
    graph.Profile = "work"
    rows = graph.Patch("/me/messages/" & messageId, Array("isRead", True), Array("id", "isRead"))
    If Not IsEmpty(rows) Then Debug.Print rows(1, 2)
End Sub
