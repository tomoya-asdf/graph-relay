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
