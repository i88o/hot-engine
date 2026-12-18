package hotengine.v1;

import static io.grpc.MethodDescriptor.generateFullMethodName;

/**
 */
@javax.annotation.Generated(
    value = "by gRPC proto compiler (version 1.62.2)",
    comments = "Source: hot_update.proto")
@io.grpc.stub.annotations.GrpcGenerated
public final class HotUpdateServiceGrpc {

  private HotUpdateServiceGrpc() {}

  public static final java.lang.String SERVICE_NAME = "hotengine.v1.HotUpdateService";

  // Static method descriptors that strictly reflect the proto.
  private static volatile io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.GetManifestRequest,
      hotengine.v1.HotUpdate.GetManifestResponse> getGetManifestMethod;

  @io.grpc.stub.annotations.RpcMethod(
      fullMethodName = SERVICE_NAME + '/' + "GetManifest",
      requestType = hotengine.v1.HotUpdate.GetManifestRequest.class,
      responseType = hotengine.v1.HotUpdate.GetManifestResponse.class,
      methodType = io.grpc.MethodDescriptor.MethodType.UNARY)
  public static io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.GetManifestRequest,
      hotengine.v1.HotUpdate.GetManifestResponse> getGetManifestMethod() {
    io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.GetManifestRequest, hotengine.v1.HotUpdate.GetManifestResponse> getGetManifestMethod;
    if ((getGetManifestMethod = HotUpdateServiceGrpc.getGetManifestMethod) == null) {
      synchronized (HotUpdateServiceGrpc.class) {
        if ((getGetManifestMethod = HotUpdateServiceGrpc.getGetManifestMethod) == null) {
          HotUpdateServiceGrpc.getGetManifestMethod = getGetManifestMethod =
              io.grpc.MethodDescriptor.<hotengine.v1.HotUpdate.GetManifestRequest, hotengine.v1.HotUpdate.GetManifestResponse>newBuilder()
              .setType(io.grpc.MethodDescriptor.MethodType.UNARY)
              .setFullMethodName(generateFullMethodName(SERVICE_NAME, "GetManifest"))
              .setSampledToLocalTracing(true)
              .setRequestMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.GetManifestRequest.getDefaultInstance()))
              .setResponseMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.GetManifestResponse.getDefaultInstance()))
              .setSchemaDescriptor(new HotUpdateServiceMethodDescriptorSupplier("GetManifest"))
              .build();
        }
      }
    }
    return getGetManifestMethod;
  }

  private static volatile io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.CheckUpdatesRequest,
      hotengine.v1.HotUpdate.CheckUpdatesResponse> getCheckUpdatesMethod;

  @io.grpc.stub.annotations.RpcMethod(
      fullMethodName = SERVICE_NAME + '/' + "CheckUpdates",
      requestType = hotengine.v1.HotUpdate.CheckUpdatesRequest.class,
      responseType = hotengine.v1.HotUpdate.CheckUpdatesResponse.class,
      methodType = io.grpc.MethodDescriptor.MethodType.UNARY)
  public static io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.CheckUpdatesRequest,
      hotengine.v1.HotUpdate.CheckUpdatesResponse> getCheckUpdatesMethod() {
    io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.CheckUpdatesRequest, hotengine.v1.HotUpdate.CheckUpdatesResponse> getCheckUpdatesMethod;
    if ((getCheckUpdatesMethod = HotUpdateServiceGrpc.getCheckUpdatesMethod) == null) {
      synchronized (HotUpdateServiceGrpc.class) {
        if ((getCheckUpdatesMethod = HotUpdateServiceGrpc.getCheckUpdatesMethod) == null) {
          HotUpdateServiceGrpc.getCheckUpdatesMethod = getCheckUpdatesMethod =
              io.grpc.MethodDescriptor.<hotengine.v1.HotUpdate.CheckUpdatesRequest, hotengine.v1.HotUpdate.CheckUpdatesResponse>newBuilder()
              .setType(io.grpc.MethodDescriptor.MethodType.UNARY)
              .setFullMethodName(generateFullMethodName(SERVICE_NAME, "CheckUpdates"))
              .setSampledToLocalTracing(true)
              .setRequestMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.CheckUpdatesRequest.getDefaultInstance()))
              .setResponseMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.CheckUpdatesResponse.getDefaultInstance()))
              .setSchemaDescriptor(new HotUpdateServiceMethodDescriptorSupplier("CheckUpdates"))
              .build();
        }
      }
    }
    return getCheckUpdatesMethod;
  }

  private static volatile io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.DownloadPluginRequest,
      hotengine.v1.HotUpdate.PluginChunk> getDownloadPluginMethod;

  @io.grpc.stub.annotations.RpcMethod(
      fullMethodName = SERVICE_NAME + '/' + "DownloadPlugin",
      requestType = hotengine.v1.HotUpdate.DownloadPluginRequest.class,
      responseType = hotengine.v1.HotUpdate.PluginChunk.class,
      methodType = io.grpc.MethodDescriptor.MethodType.SERVER_STREAMING)
  public static io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.DownloadPluginRequest,
      hotengine.v1.HotUpdate.PluginChunk> getDownloadPluginMethod() {
    io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.DownloadPluginRequest, hotengine.v1.HotUpdate.PluginChunk> getDownloadPluginMethod;
    if ((getDownloadPluginMethod = HotUpdateServiceGrpc.getDownloadPluginMethod) == null) {
      synchronized (HotUpdateServiceGrpc.class) {
        if ((getDownloadPluginMethod = HotUpdateServiceGrpc.getDownloadPluginMethod) == null) {
          HotUpdateServiceGrpc.getDownloadPluginMethod = getDownloadPluginMethod =
              io.grpc.MethodDescriptor.<hotengine.v1.HotUpdate.DownloadPluginRequest, hotengine.v1.HotUpdate.PluginChunk>newBuilder()
              .setType(io.grpc.MethodDescriptor.MethodType.SERVER_STREAMING)
              .setFullMethodName(generateFullMethodName(SERVICE_NAME, "DownloadPlugin"))
              .setSampledToLocalTracing(true)
              .setRequestMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.DownloadPluginRequest.getDefaultInstance()))
              .setResponseMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.PluginChunk.getDefaultInstance()))
              .setSchemaDescriptor(new HotUpdateServiceMethodDescriptorSupplier("DownloadPlugin"))
              .build();
        }
      }
    }
    return getDownloadPluginMethod;
  }

  private static volatile io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.ReportStatusRequest,
      hotengine.v1.HotUpdate.ReportStatusResponse> getReportStatusMethod;

  @io.grpc.stub.annotations.RpcMethod(
      fullMethodName = SERVICE_NAME + '/' + "ReportStatus",
      requestType = hotengine.v1.HotUpdate.ReportStatusRequest.class,
      responseType = hotengine.v1.HotUpdate.ReportStatusResponse.class,
      methodType = io.grpc.MethodDescriptor.MethodType.UNARY)
  public static io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.ReportStatusRequest,
      hotengine.v1.HotUpdate.ReportStatusResponse> getReportStatusMethod() {
    io.grpc.MethodDescriptor<hotengine.v1.HotUpdate.ReportStatusRequest, hotengine.v1.HotUpdate.ReportStatusResponse> getReportStatusMethod;
    if ((getReportStatusMethod = HotUpdateServiceGrpc.getReportStatusMethod) == null) {
      synchronized (HotUpdateServiceGrpc.class) {
        if ((getReportStatusMethod = HotUpdateServiceGrpc.getReportStatusMethod) == null) {
          HotUpdateServiceGrpc.getReportStatusMethod = getReportStatusMethod =
              io.grpc.MethodDescriptor.<hotengine.v1.HotUpdate.ReportStatusRequest, hotengine.v1.HotUpdate.ReportStatusResponse>newBuilder()
              .setType(io.grpc.MethodDescriptor.MethodType.UNARY)
              .setFullMethodName(generateFullMethodName(SERVICE_NAME, "ReportStatus"))
              .setSampledToLocalTracing(true)
              .setRequestMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.ReportStatusRequest.getDefaultInstance()))
              .setResponseMarshaller(io.grpc.protobuf.ProtoUtils.marshaller(
                  hotengine.v1.HotUpdate.ReportStatusResponse.getDefaultInstance()))
              .setSchemaDescriptor(new HotUpdateServiceMethodDescriptorSupplier("ReportStatus"))
              .build();
        }
      }
    }
    return getReportStatusMethod;
  }

  /**
   * Creates a new async stub that supports all call types for the service
   */
  public static HotUpdateServiceStub newStub(io.grpc.Channel channel) {
    io.grpc.stub.AbstractStub.StubFactory<HotUpdateServiceStub> factory =
      new io.grpc.stub.AbstractStub.StubFactory<HotUpdateServiceStub>() {
        @java.lang.Override
        public HotUpdateServiceStub newStub(io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
          return new HotUpdateServiceStub(channel, callOptions);
        }
      };
    return HotUpdateServiceStub.newStub(factory, channel);
  }

  /**
   * Creates a new blocking-style stub that supports unary and streaming output calls on the service
   */
  public static HotUpdateServiceBlockingStub newBlockingStub(
      io.grpc.Channel channel) {
    io.grpc.stub.AbstractStub.StubFactory<HotUpdateServiceBlockingStub> factory =
      new io.grpc.stub.AbstractStub.StubFactory<HotUpdateServiceBlockingStub>() {
        @java.lang.Override
        public HotUpdateServiceBlockingStub newStub(io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
          return new HotUpdateServiceBlockingStub(channel, callOptions);
        }
      };
    return HotUpdateServiceBlockingStub.newStub(factory, channel);
  }

  /**
   * Creates a new ListenableFuture-style stub that supports unary calls on the service
   */
  public static HotUpdateServiceFutureStub newFutureStub(
      io.grpc.Channel channel) {
    io.grpc.stub.AbstractStub.StubFactory<HotUpdateServiceFutureStub> factory =
      new io.grpc.stub.AbstractStub.StubFactory<HotUpdateServiceFutureStub>() {
        @java.lang.Override
        public HotUpdateServiceFutureStub newStub(io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
          return new HotUpdateServiceFutureStub(channel, callOptions);
        }
      };
    return HotUpdateServiceFutureStub.newStub(factory, channel);
  }

  /**
   */
  public interface AsyncService {

    /**
     * <pre>
     * 获取服务端清单快照。
     * </pre>
     */
    default void getManifest(hotengine.v1.HotUpdate.GetManifestRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.GetManifestResponse> responseObserver) {
      io.grpc.stub.ServerCalls.asyncUnimplementedUnaryCall(getGetManifestMethod(), responseObserver);
    }

    /**
     * <pre>
     * 检查更新（对比客户端版本表）。
     * </pre>
     */
    default void checkUpdates(hotengine.v1.HotUpdate.CheckUpdatesRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.CheckUpdatesResponse> responseObserver) {
      io.grpc.stub.ServerCalls.asyncUnimplementedUnaryCall(getCheckUpdatesMethod(), responseObserver);
    }

    /**
     * <pre>
     * 分块下载插件工件（服务端流式）。
     * </pre>
     */
    default void downloadPlugin(hotengine.v1.HotUpdate.DownloadPluginRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.PluginChunk> responseObserver) {
      io.grpc.stub.ServerCalls.asyncUnimplementedUnaryCall(getDownloadPluginMethod(), responseObserver);
    }

    /**
     * <pre>
     * 上报同步结果（审计与监控）。
     * </pre>
     */
    default void reportStatus(hotengine.v1.HotUpdate.ReportStatusRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.ReportStatusResponse> responseObserver) {
      io.grpc.stub.ServerCalls.asyncUnimplementedUnaryCall(getReportStatusMethod(), responseObserver);
    }
  }

  /**
   * Base class for the server implementation of the service HotUpdateService.
   */
  public static abstract class HotUpdateServiceImplBase
      implements io.grpc.BindableService, AsyncService {

    @java.lang.Override public final io.grpc.ServerServiceDefinition bindService() {
      return HotUpdateServiceGrpc.bindService(this);
    }
  }

  /**
   * A stub to allow clients to do asynchronous rpc calls to service HotUpdateService.
   */
  public static final class HotUpdateServiceStub
      extends io.grpc.stub.AbstractAsyncStub<HotUpdateServiceStub> {
    private HotUpdateServiceStub(
        io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
      super(channel, callOptions);
    }

    @java.lang.Override
    protected HotUpdateServiceStub build(
        io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
      return new HotUpdateServiceStub(channel, callOptions);
    }

    /**
     * <pre>
     * 获取服务端清单快照。
     * </pre>
     */
    public void getManifest(hotengine.v1.HotUpdate.GetManifestRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.GetManifestResponse> responseObserver) {
      io.grpc.stub.ClientCalls.asyncUnaryCall(
          getChannel().newCall(getGetManifestMethod(), getCallOptions()), request, responseObserver);
    }

    /**
     * <pre>
     * 检查更新（对比客户端版本表）。
     * </pre>
     */
    public void checkUpdates(hotengine.v1.HotUpdate.CheckUpdatesRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.CheckUpdatesResponse> responseObserver) {
      io.grpc.stub.ClientCalls.asyncUnaryCall(
          getChannel().newCall(getCheckUpdatesMethod(), getCallOptions()), request, responseObserver);
    }

    /**
     * <pre>
     * 分块下载插件工件（服务端流式）。
     * </pre>
     */
    public void downloadPlugin(hotengine.v1.HotUpdate.DownloadPluginRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.PluginChunk> responseObserver) {
      io.grpc.stub.ClientCalls.asyncServerStreamingCall(
          getChannel().newCall(getDownloadPluginMethod(), getCallOptions()), request, responseObserver);
    }

    /**
     * <pre>
     * 上报同步结果（审计与监控）。
     * </pre>
     */
    public void reportStatus(hotengine.v1.HotUpdate.ReportStatusRequest request,
        io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.ReportStatusResponse> responseObserver) {
      io.grpc.stub.ClientCalls.asyncUnaryCall(
          getChannel().newCall(getReportStatusMethod(), getCallOptions()), request, responseObserver);
    }
  }

  /**
   * A stub to allow clients to do synchronous rpc calls to service HotUpdateService.
   */
  public static final class HotUpdateServiceBlockingStub
      extends io.grpc.stub.AbstractBlockingStub<HotUpdateServiceBlockingStub> {
    private HotUpdateServiceBlockingStub(
        io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
      super(channel, callOptions);
    }

    @java.lang.Override
    protected HotUpdateServiceBlockingStub build(
        io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
      return new HotUpdateServiceBlockingStub(channel, callOptions);
    }

    /**
     * <pre>
     * 获取服务端清单快照。
     * </pre>
     */
    public hotengine.v1.HotUpdate.GetManifestResponse getManifest(hotengine.v1.HotUpdate.GetManifestRequest request) {
      return io.grpc.stub.ClientCalls.blockingUnaryCall(
          getChannel(), getGetManifestMethod(), getCallOptions(), request);
    }

    /**
     * <pre>
     * 检查更新（对比客户端版本表）。
     * </pre>
     */
    public hotengine.v1.HotUpdate.CheckUpdatesResponse checkUpdates(hotengine.v1.HotUpdate.CheckUpdatesRequest request) {
      return io.grpc.stub.ClientCalls.blockingUnaryCall(
          getChannel(), getCheckUpdatesMethod(), getCallOptions(), request);
    }

    /**
     * <pre>
     * 分块下载插件工件（服务端流式）。
     * </pre>
     */
    public java.util.Iterator<hotengine.v1.HotUpdate.PluginChunk> downloadPlugin(
        hotengine.v1.HotUpdate.DownloadPluginRequest request) {
      return io.grpc.stub.ClientCalls.blockingServerStreamingCall(
          getChannel(), getDownloadPluginMethod(), getCallOptions(), request);
    }

    /**
     * <pre>
     * 上报同步结果（审计与监控）。
     * </pre>
     */
    public hotengine.v1.HotUpdate.ReportStatusResponse reportStatus(hotengine.v1.HotUpdate.ReportStatusRequest request) {
      return io.grpc.stub.ClientCalls.blockingUnaryCall(
          getChannel(), getReportStatusMethod(), getCallOptions(), request);
    }
  }

  /**
   * A stub to allow clients to do ListenableFuture-style rpc calls to service HotUpdateService.
   */
  public static final class HotUpdateServiceFutureStub
      extends io.grpc.stub.AbstractFutureStub<HotUpdateServiceFutureStub> {
    private HotUpdateServiceFutureStub(
        io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
      super(channel, callOptions);
    }

    @java.lang.Override
    protected HotUpdateServiceFutureStub build(
        io.grpc.Channel channel, io.grpc.CallOptions callOptions) {
      return new HotUpdateServiceFutureStub(channel, callOptions);
    }

    /**
     * <pre>
     * 获取服务端清单快照。
     * </pre>
     */
    public com.google.common.util.concurrent.ListenableFuture<hotengine.v1.HotUpdate.GetManifestResponse> getManifest(
        hotengine.v1.HotUpdate.GetManifestRequest request) {
      return io.grpc.stub.ClientCalls.futureUnaryCall(
          getChannel().newCall(getGetManifestMethod(), getCallOptions()), request);
    }

    /**
     * <pre>
     * 检查更新（对比客户端版本表）。
     * </pre>
     */
    public com.google.common.util.concurrent.ListenableFuture<hotengine.v1.HotUpdate.CheckUpdatesResponse> checkUpdates(
        hotengine.v1.HotUpdate.CheckUpdatesRequest request) {
      return io.grpc.stub.ClientCalls.futureUnaryCall(
          getChannel().newCall(getCheckUpdatesMethod(), getCallOptions()), request);
    }

    /**
     * <pre>
     * 上报同步结果（审计与监控）。
     * </pre>
     */
    public com.google.common.util.concurrent.ListenableFuture<hotengine.v1.HotUpdate.ReportStatusResponse> reportStatus(
        hotengine.v1.HotUpdate.ReportStatusRequest request) {
      return io.grpc.stub.ClientCalls.futureUnaryCall(
          getChannel().newCall(getReportStatusMethod(), getCallOptions()), request);
    }
  }

  private static final int METHODID_GET_MANIFEST = 0;
  private static final int METHODID_CHECK_UPDATES = 1;
  private static final int METHODID_DOWNLOAD_PLUGIN = 2;
  private static final int METHODID_REPORT_STATUS = 3;

  private static final class MethodHandlers<Req, Resp> implements
      io.grpc.stub.ServerCalls.UnaryMethod<Req, Resp>,
      io.grpc.stub.ServerCalls.ServerStreamingMethod<Req, Resp>,
      io.grpc.stub.ServerCalls.ClientStreamingMethod<Req, Resp>,
      io.grpc.stub.ServerCalls.BidiStreamingMethod<Req, Resp> {
    private final AsyncService serviceImpl;
    private final int methodId;

    MethodHandlers(AsyncService serviceImpl, int methodId) {
      this.serviceImpl = serviceImpl;
      this.methodId = methodId;
    }

    @java.lang.Override
    @java.lang.SuppressWarnings("unchecked")
    public void invoke(Req request, io.grpc.stub.StreamObserver<Resp> responseObserver) {
      switch (methodId) {
        case METHODID_GET_MANIFEST:
          serviceImpl.getManifest((hotengine.v1.HotUpdate.GetManifestRequest) request,
              (io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.GetManifestResponse>) responseObserver);
          break;
        case METHODID_CHECK_UPDATES:
          serviceImpl.checkUpdates((hotengine.v1.HotUpdate.CheckUpdatesRequest) request,
              (io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.CheckUpdatesResponse>) responseObserver);
          break;
        case METHODID_DOWNLOAD_PLUGIN:
          serviceImpl.downloadPlugin((hotengine.v1.HotUpdate.DownloadPluginRequest) request,
              (io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.PluginChunk>) responseObserver);
          break;
        case METHODID_REPORT_STATUS:
          serviceImpl.reportStatus((hotengine.v1.HotUpdate.ReportStatusRequest) request,
              (io.grpc.stub.StreamObserver<hotengine.v1.HotUpdate.ReportStatusResponse>) responseObserver);
          break;
        default:
          throw new AssertionError();
      }
    }

    @java.lang.Override
    @java.lang.SuppressWarnings("unchecked")
    public io.grpc.stub.StreamObserver<Req> invoke(
        io.grpc.stub.StreamObserver<Resp> responseObserver) {
      switch (methodId) {
        default:
          throw new AssertionError();
      }
    }
  }

  public static final io.grpc.ServerServiceDefinition bindService(AsyncService service) {
    return io.grpc.ServerServiceDefinition.builder(getServiceDescriptor())
        .addMethod(
          getGetManifestMethod(),
          io.grpc.stub.ServerCalls.asyncUnaryCall(
            new MethodHandlers<
              hotengine.v1.HotUpdate.GetManifestRequest,
              hotengine.v1.HotUpdate.GetManifestResponse>(
                service, METHODID_GET_MANIFEST)))
        .addMethod(
          getCheckUpdatesMethod(),
          io.grpc.stub.ServerCalls.asyncUnaryCall(
            new MethodHandlers<
              hotengine.v1.HotUpdate.CheckUpdatesRequest,
              hotengine.v1.HotUpdate.CheckUpdatesResponse>(
                service, METHODID_CHECK_UPDATES)))
        .addMethod(
          getDownloadPluginMethod(),
          io.grpc.stub.ServerCalls.asyncServerStreamingCall(
            new MethodHandlers<
              hotengine.v1.HotUpdate.DownloadPluginRequest,
              hotengine.v1.HotUpdate.PluginChunk>(
                service, METHODID_DOWNLOAD_PLUGIN)))
        .addMethod(
          getReportStatusMethod(),
          io.grpc.stub.ServerCalls.asyncUnaryCall(
            new MethodHandlers<
              hotengine.v1.HotUpdate.ReportStatusRequest,
              hotengine.v1.HotUpdate.ReportStatusResponse>(
                service, METHODID_REPORT_STATUS)))
        .build();
  }

  private static abstract class HotUpdateServiceBaseDescriptorSupplier
      implements io.grpc.protobuf.ProtoFileDescriptorSupplier, io.grpc.protobuf.ProtoServiceDescriptorSupplier {
    HotUpdateServiceBaseDescriptorSupplier() {}

    @java.lang.Override
    public com.google.protobuf.Descriptors.FileDescriptor getFileDescriptor() {
      return hotengine.v1.HotUpdate.getDescriptor();
    }

    @java.lang.Override
    public com.google.protobuf.Descriptors.ServiceDescriptor getServiceDescriptor() {
      return getFileDescriptor().findServiceByName("HotUpdateService");
    }
  }

  private static final class HotUpdateServiceFileDescriptorSupplier
      extends HotUpdateServiceBaseDescriptorSupplier {
    HotUpdateServiceFileDescriptorSupplier() {}
  }

  private static final class HotUpdateServiceMethodDescriptorSupplier
      extends HotUpdateServiceBaseDescriptorSupplier
      implements io.grpc.protobuf.ProtoMethodDescriptorSupplier {
    private final java.lang.String methodName;

    HotUpdateServiceMethodDescriptorSupplier(java.lang.String methodName) {
      this.methodName = methodName;
    }

    @java.lang.Override
    public com.google.protobuf.Descriptors.MethodDescriptor getMethodDescriptor() {
      return getServiceDescriptor().findMethodByName(methodName);
    }
  }

  private static volatile io.grpc.ServiceDescriptor serviceDescriptor;

  public static io.grpc.ServiceDescriptor getServiceDescriptor() {
    io.grpc.ServiceDescriptor result = serviceDescriptor;
    if (result == null) {
      synchronized (HotUpdateServiceGrpc.class) {
        result = serviceDescriptor;
        if (result == null) {
          serviceDescriptor = result = io.grpc.ServiceDescriptor.newBuilder(SERVICE_NAME)
              .setSchemaDescriptor(new HotUpdateServiceFileDescriptorSupplier())
              .addMethod(getGetManifestMethod())
              .addMethod(getCheckUpdatesMethod())
              .addMethod(getDownloadPluginMethod())
              .addMethod(getReportStatusMethod())
              .build();
        }
      }
    }
    return result;
  }
}
