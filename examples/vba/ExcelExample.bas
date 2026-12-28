Attribute VB_Name = "ExcelExample"
Option Explicit

Public Sub ShowMail()
    Dim graph As New GraphRelayClient, rows As Variant
    graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
    graph.Profile = "work"
    rows = graph.GetRows("/me/messages?$select=id,subject&$top=10", Array("id", "subject"))
    WriteGraphRows ThisWorkbook.Worksheets(1).Range("A2"), rows
End Sub
