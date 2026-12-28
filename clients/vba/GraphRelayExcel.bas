Attribute VB_Name = "GraphRelayExcel"
Option Explicit

Public Sub WriteGraphRows(ByVal anchor As Range, ByVal rows As Variant)
    Dim dest As Range, i As Long, j As Long
    If IsEmpty(rows) Then Exit Sub
    For i = 1 To UBound(rows, 1)
        For j = 1 To UBound(rows, 2)
            If Len(rows(i, j)) Then rows(i, j) = "'" & rows(i, j)
        Next j
    Next i
    Set dest = anchor.Cells(1, 1).Resize(UBound(rows, 1), UBound(rows, 2))
    dest.NumberFormat = "@"
    dest.Value2 = rows
End Sub
