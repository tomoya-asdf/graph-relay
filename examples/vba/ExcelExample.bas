Attribute VB_Name = "ExcelExample"
Option Explicit

Public Sub ShowMail()
    Dim graph As New GraphRelayClient, rows As Variant
    graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
    graph.Profile = "work"
    rows = graph.GetRows("/me/messages?$select=id,subject&$top=10", Array("id", "subject"))
    WriteGraphRows ThisWorkbook.Worksheets(1).Range("A2"), rows
End Sub

Public Sub UpdateFolder(ByVal folderId As String, ByVal changes As Range)
    ' 左列に項目名、右列に更新値を指定する。
    Dim graph As New GraphRelayClient, rows As Variant
    graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
    graph.Profile = "work"
    If Not graph.IsAuthenticated() Then Err.Raise 5
    rows = graph.Patch("/me/mailFolders/" & folderId, changes, Array("id", "displayName"))
    If Not IsEmpty(rows) Then Debug.Print rows(1, 2)
End Sub
