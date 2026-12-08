# 运行时镜像（构建产物由本地 Maven 容器编译产出，见 README 运行章节）
# 说明：本机 Docker 20.10.x 默认 seccomp 拦截 clone3，构建阶段统一在
# seccomp=unconfined 的 maven 容器中完成（docker-compose.yml 已为运行时加同样策略）。
FROM eclipse-temurin:17-jre
WORKDIR /app
COPY boot/target/ag-boot-*.jar app.jar
EXPOSE 8080
ENTRYPOINT ["java", "-jar", "app.jar"]
