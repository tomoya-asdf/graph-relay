using System;
using System.Net.Http;
using System.Threading;
using System.Threading.Tasks;
public class TransferFixture : HttpMessageHandler {
    public int Calls;
    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct) {
        if (request.Headers.Authorization != null) throw new Exception("unexpected token");
        if (request.RequestUri.Host=="graph.microsoft.com")
            return Task.FromResult(new HttpResponseMessage { Content = new ByteArrayContent(new byte[6000000]) });
        if (request.Method==HttpMethod.Get) Calls=2;
        if (request.Method==HttpMethod.Get)
            return Task.FromResult(new HttpResponseMessage { Content = new StringContent("{\"nextExpectedRanges\":[\"5242880-\"]}") });
        var range=request.Content.Headers.ContentRange;
        if (range.Length!=5242881 || range.From!=(Calls==0?0:5242880) ||
            range.To-range.From+1!=request.Content.Headers.ContentLength) throw new Exception("wrong range");
        if (++Calls==2) throw new HttpRequestException("interrupted");
        return Task.FromResult(new HttpResponseMessage((System.Net.HttpStatusCode)(Calls==1?202:201)) {
            Content = new StringContent("{\"nextExpectedRanges\":[\"5242880-\"]}")
        });
    }
}
